//! The app (`ui/app.h`, docs/ATRAMENT.md "Views and entities"): it owns every entity — the state
//! of views and models — and the windows, the text system and the atlas, and runs the effects of
//! updates (notifications, events, releases) when an update ends.
//!
//! ```ignore
//! let counter = app.new_entity(|_| Counter::default());      // Entity<Counter>: a counted handle
//! counter.update(&mut app, |c, cx| { c.count += 1; cx.notify(); });
//! let c: &Counter = counter.read(&app);
//! ```
//!
//! A type implementing [`Render`] is a view: its entity converts to an element. `cx.notify()` makes
//! every window that drew the entity draw again.
//!
//! Entities whose handles are all gone are destroyed when the current update ends (never in the
//! middle of one). Hold other entities weakly ([`WeakEntity`]) where they could hold you back, or
//! the cycle stays alive until the App ends. An entity is leased out of the App while it is being
//! updated (GPUI's model): reading or updating the same entity inside its own update panics.
//!
//! One thread: the App and everything it owns belong to the thread that made it.

use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::marker::PhantomData;
use std::ops::{Deref, DerefMut};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use atrament_layout::{LayoutStyle, NodeId};
use atrament_scene::Atlas;
use atrament_text::{FontCollection, TextSystem};

use crate::element::{AnyElement, Element, ElementId, IntoElement};
use crate::events::PlatformInput;
use crate::keymap::Keymap;
use crate::platform::{
    Answer, DecodedImage, FilePickRequest, MediaInfo, MediaPlayer, Platform, PlatformWindow,
    ShareRequest, TaskId, Waker, WakerInner,
};
use crate::window::Window;

/// Slot index in the low 32 bits, generation in the high 32; 0: none.
pub type EntityId = u64;
pub const NO_ENTITY: EntityId = 0;

fn slot_index(id: EntityId) -> usize {
    (id & 0xffff_ffff) as usize
}
fn slot_generation(id: EntityId) -> u32 {
    (id >> 32) as u32
}
fn make_entity_id(index: usize, generation: u32) -> EntityId {
    ((generation as u64) << 32) | index as u64
}

/// The strong counts, shared with the handles so they count without the App.
#[derive(Debug, Default)]
struct RefCounts {
    /// (generation, strong) per slot.
    slots: Vec<(u32, u32)>,
    dropped: Vec<EntityId>,
}

impl RefCounts {
    fn slot(&mut self, id: EntityId) -> Option<&mut (u32, u32)> {
        let i = slot_index(id);
        if i == 0 {
            return None;
        }
        self.slots.get_mut(i).filter(|s| s.0 == slot_generation(id))
    }
    fn retain(&mut self, id: EntityId) {
        if let Some(s) = self.slot(id) {
            s.1 += 1;
        }
    }
    fn release(&mut self, id: EntityId) {
        if let Some(s) = self.slot(id)
            && s.1 > 0
        {
            s.1 -= 1;
            if s.1 == 0 {
                self.dropped.push(id);
            }
        }
    }
    fn is_alive(&mut self, id: EntityId) -> bool {
        self.slot(id).is_some_and(|s| s.1 > 0)
    }
}

/// A counted handle to an entity of type `T`.
pub struct Entity<T: 'static> {
    id: EntityId,
    counts: Weak<RefCell<RefCounts>>,
    _t: PhantomData<fn() -> T>,
}

impl<T> std::fmt::Debug for Entity<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Entity<{}>({:#x})", std::any::type_name::<T>(), self.id)
    }
}

impl<T> Clone for Entity<T> {
    fn clone(&self) -> Self {
        if let Some(c) = self.counts.upgrade() {
            c.borrow_mut().retain(self.id);
        }
        Entity {
            id: self.id,
            counts: self.counts.clone(),
            _t: PhantomData,
        }
    }
}

impl<T> Drop for Entity<T> {
    fn drop(&mut self) {
        if let Some(c) = self.counts.upgrade() {
            c.borrow_mut().release(self.id);
        }
    }
}

impl<T> PartialEq for Entity<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl<T: 'static> Entity<T> {
    pub fn id(&self) -> EntityId {
        self.id
    }
    /// The entity's state; panics while it is being updated (leased out).
    pub fn read<'a>(&self, app: &'a App) -> &'a T {
        app.read_entity(self.id)
            .expect("Entity::read of an entity being updated or released")
    }
    /// Runs `f(&mut T, &mut Context<T>)` in an update and returns what it returns.
    pub fn update<R>(&self, app: &mut App, f: impl FnOnce(&mut T, &mut Context<T>) -> R) -> R {
        app.update_entity(self.id, f)
            .expect("Entity::update of an entity being updated or released")
    }
    pub fn downgrade(&self) -> WeakEntity<T> {
        WeakEntity {
            id: self.id,
            counts: self.counts.clone(),
            _t: PhantomData,
        }
    }
}

/// A handle that does not keep the entity alive.
pub struct WeakEntity<T: 'static> {
    id: EntityId,
    counts: Weak<RefCell<RefCounts>>,
    _t: PhantomData<fn() -> T>,
}

impl<T> std::fmt::Debug for WeakEntity<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "WeakEntity<{}>({:#x})",
            std::any::type_name::<T>(),
            self.id
        )
    }
}

impl<T> Clone for WeakEntity<T> {
    fn clone(&self) -> Self {
        WeakEntity {
            id: self.id,
            counts: self.counts.clone(),
            _t: PhantomData,
        }
    }
}

impl<T: 'static> WeakEntity<T> {
    pub fn id(&self) -> EntityId {
        self.id
    }
    pub fn upgrade(&self) -> Option<Entity<T>> {
        let c = self.counts.upgrade()?;
        let mut c = c.borrow_mut();
        if !c.is_alive(self.id) {
            return None;
        }
        c.retain(self.id);
        Some(Entity {
            id: self.id,
            counts: self.counts.clone(),
            _t: PhantomData,
        })
    }
    /// Runs `f` if the entity is still alive (and not being updated); its result, or none.
    pub fn update<R>(
        &self,
        app: &mut App,
        f: impl FnOnce(&mut T, &mut Context<T>) -> R,
    ) -> Option<R> {
        app.update_entity(self.id, f)
    }
}

/// Unsubscribes when dropped (RAII); `detach()` keeps it for the App's lifetime.
#[must_use = "a subscription ends when it is dropped"]
pub struct Subscription {
    id: u64,
    registry: Weak<RefCell<Subscriptions>>,
}

impl std::fmt::Debug for Subscription {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Subscription({})", self.id)
    }
}

impl Subscription {
    pub fn detach(mut self) {
        self.id = 0;
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if self.id == 0 {
            return;
        }
        if let Some(r) = self.registry.upgrade() {
            r.borrow_mut().remove(self.id);
        }
    }
}

type Callback = Rc<RefCell<dyn FnMut(&mut App)>>;
type EventCallback = Rc<RefCell<dyn FnMut(&dyn Any, &mut App)>>;

#[derive(Default)]
struct Subscriptions {
    next: u64,
    observers: HashMap<u64, (EntityId, Callback)>,
    subscribers: HashMap<u64, (EntityId, TypeId, EventCallback)>,
    releases: HashMap<u64, (EntityId, Box<dyn FnOnce(&mut App)>)>,
    timers: HashMap<u64, TaskId>,
    /// Timers whose subscription went: the platform is told at the next flush.
    cancelled: Vec<TaskId>,
}

impl Subscriptions {
    fn next_id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
    fn remove(&mut self, id: u64) {
        self.observers.remove(&id);
        self.subscribers.remove(&id);
        self.releases.remove(&id);
        if let Some(task) = self.timers.remove(&id) {
            self.cancelled.push(task);
        }
    }
}

/// Something that can hold the keyboard focus; made once (`cx.focus_handle()`), kept by the view
/// across frames. Copies share the identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FocusHandle(u64);

impl FocusHandle {
    #[allow(clippy::new_without_default)]
    pub fn new() -> FocusHandle {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        FocusHandle(NEXT.fetch_add(1, Ordering::Relaxed))
    }
    pub fn id(&self) -> u64 {
        self.0
    }
    pub(crate) fn from_id(id: u64) -> FocusHandle {
        FocusHandle(id)
    }
    pub fn is_focused(&self, window: &Window) -> bool {
        window.is_focused(self.0)
    }
    /// This handle or an element inside the one tracking it has the focus.
    pub fn contains_focus(&self, window: &Window) -> bool {
        window.focus_within(self.0)
    }
    pub fn focus(&self, window: &mut Window) {
        window.focus(self);
    }
}

/// A view: an entity that renders an element tree for every frame.
pub trait Render: 'static + Sized {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement;
}

/// A view of any type.
#[derive(Clone, Copy)]
pub struct AnyView {
    pub id: EntityId,
    render: fn(&mut App, EntityId, &mut Window) -> Option<AnyElement>,
}

impl std::fmt::Debug for AnyView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AnyView({:#x})", self.id)
    }
}

fn render_view<T: Render>(app: &mut App, id: EntityId, window: &mut Window) -> Option<AnyElement> {
    app.update_entity::<T, _>(id, |t, cx| t.render(window, cx).into_any())
}

impl<T: Render> Entity<T> {
    pub fn view(&self) -> AnyView {
        AnyView {
            id: self.id,
            render: render_view::<T>,
        }
    }
}

/// Draws a view: renders it in its entity's context and lays out, prepaints and paints what it
/// returned, under the view's identity (`ElementId::number(entity)`).
struct ViewElement {
    view: AnyView,
    child: Option<AnyElement>,
}

impl Element for ViewElement {
    fn request_layout(&mut self, window: &mut Window, cx: &mut App) -> NodeId {
        window.record_view(self.view.id);
        self.child = (self.view.render)(cx, self.view.id, window);
        match &mut self.child {
            Some(c) => c.request_layout(window, cx),
            None => window.request_layout(&LayoutStyle::default(), &[]),
        }
    }
    fn prepaint(&mut self, _bounds: atrament_base::Rect, window: &mut Window, cx: &mut App) {
        if let Some(c) = &mut self.child {
            c.prepaint(window, cx);
        }
    }
    fn paint(&mut self, _bounds: atrament_base::Rect, window: &mut Window, cx: &mut App) {
        if let Some(c) = &mut self.child {
            c.paint(window, cx);
        }
    }
    fn id(&self) -> Option<ElementId> {
        Some(ElementId::number(self.view.id))
    }
}

impl IntoElement for AnyView {
    fn into_any(self) -> AnyElement {
        AnyElement::new(ViewElement {
            view: self,
            child: None,
        })
    }
}

impl<T: Render> IntoElement for Entity<T> {
    fn into_any(self) -> AnyElement {
        self.view().into_any()
    }
}

impl<T: Render> IntoElement for &Entity<T> {
    fn into_any(self) -> AnyElement {
        self.view().into_any()
    }
}

/// A window's place in the App.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowId(pub usize);

struct Task {
    /// A timer's subscription (it runs only while that is alive).
    subscription: Option<u64>,
    run: Box<dyn FnOnce(&mut App)>,
}

pub struct App {
    platform: Rc<dyn Platform>,
    text_system: Rc<RefCell<TextSystem>>,
    pub(crate) atlas: Atlas,
    keymap: Keymap,
    counts: Rc<RefCell<RefCounts>>,
    states: Vec<Option<Box<dyn Any>>>,
    free: Vec<usize>,
    subscriptions: Rc<RefCell<Subscriptions>>,
    windows: Vec<Option<Box<Window>>>,
    /// Windows closed while they were leased out.
    closed: Vec<WindowId>,
    tasks: HashMap<TaskId, Task>,
    next_task: TaskId,
    /// The closures of the wakers handed out (`App::waker`), by their tasks.
    wakers: HashMap<TaskId, (Weak<WakerInner>, Box<dyn FnMut(&mut App)>)>,
    /// Wakers whose every clone is gone: their closures go at the next task.
    dead_wakers: Rc<RefCell<Vec<TaskId>>>,
    deferred: Vec<Box<dyn FnOnce(&mut App)>>,
    defer_posted: Option<TaskId>,
    notified: Vec<EntityId>,
    events: Vec<(EntityId, TypeId, Rc<dyn Any>)>,
    depth: u32,
    flushing: bool,
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("entities", &self.entity_count())
            .field("windows", &self.windows.iter().flatten().count())
            .finish()
    }
}

impl App {
    pub fn new(platform: Rc<dyn Platform>, fonts: FontCollection) -> App {
        App::with_text_system(platform, Rc::new(RefCell::new(TextSystem::new(fonts))))
    }

    /// An App drawing text with a text system shared with others (tests).
    pub fn with_text_system(platform: Rc<dyn Platform>, text: Rc<RefCell<TextSystem>>) -> App {
        App {
            platform,
            text_system: text,
            atlas: Atlas::new(1024),
            keymap: Keymap::default(),
            // Slot 0 is never used: EntityId 0 means none.
            counts: Rc::new(RefCell::new(RefCounts {
                slots: vec![(1, 0)],
                dropped: Vec::new(),
            })),
            states: vec![None],
            free: Vec::new(),
            subscriptions: Rc::new(RefCell::new(Subscriptions::default())),
            windows: Vec::new(),
            closed: Vec::new(),
            tasks: HashMap::new(),
            next_task: 1,
            wakers: HashMap::new(),
            dead_wakers: Rc::new(RefCell::new(Vec::new())),
            deferred: Vec::new(),
            defer_posted: None,
            notified: Vec::new(),
            events: Vec::new(),
            depth: 0,
            flushing: false,
        }
    }

    pub fn platform(&self) -> &Rc<dyn Platform> {
        &self.platform
    }
    pub fn text_system(&self) -> &Rc<RefCell<TextSystem>> {
        &self.text_system
    }
    pub fn atlas(&self) -> &Atlas {
        &self.atlas
    }
    pub fn atlas_mut(&mut self) -> &mut Atlas {
        &mut self.atlas
    }
    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }
    pub fn keymap_mut(&mut self) -> &mut Keymap {
        &mut self.keymap
    }

    /// Fonts that come after the first frame (`App::addFonts`): when they may change a text (the
    /// collection's generation), every window draws again with them. A font the collection has
    /// already, bytes that are no font or no sources ask for nothing. The faces added.
    pub fn add_fonts(&mut self, sources: &[atrament_text::FontSource]) -> usize {
        let (added, changed) = {
            let mut ts = self.text_system.borrow_mut();
            let before = ts.fonts().generation();
            let added = ts.fonts_mut().add_fonts(sources).len();
            (added, ts.fonts().generation() != before)
        };
        if changed {
            self.refresh_windows();
        }
        added
    }

    /// One font file that comes after the first frame (`add_fonts`).
    pub fn add_font_file(&mut self, path: impl AsRef<std::path::Path>) -> usize {
        self.add_fonts(&[atrament_text::FontSource::File(path.as_ref().to_path_buf())])
    }

    // --- entities

    pub fn new_entity<T: 'static>(
        &mut self,
        build: impl FnOnce(&mut Context<T>) -> T,
    ) -> Entity<T> {
        let index = match self.free.pop() {
            Some(i) => i,
            None => {
                self.states.push(None);
                self.counts.borrow_mut().slots.push((1, 0));
                self.states.len() - 1
            }
        };
        let id = {
            let mut c = self.counts.borrow_mut();
            let slot = &mut c.slots[index];
            slot.1 = 1;
            make_entity_id(index, slot.0)
        };
        let handle = Entity {
            id,
            counts: Rc::downgrade(&self.counts),
            _t: PhantomData,
        };
        self.depth += 1;
        let value = {
            let mut cx = Context {
                app: self,
                id,
                _t: PhantomData,
            };
            build(&mut cx)
        };
        self.states[index] = Some(Box::new(value));
        self.end_update();
        handle
    }

    pub fn is_alive(&self, id: EntityId) -> bool {
        self.counts.borrow_mut().is_alive(id)
    }

    fn live_slot(&self, id: EntityId) -> Option<usize> {
        let i = slot_index(id);
        let c = self.counts.borrow();
        let s = c.slots.get(i)?;
        (i != 0 && s.0 == slot_generation(id)).then_some(i)
    }

    /// An entity's state (none: released, being updated, or of another type).
    pub fn read_entity<T: 'static>(&self, id: EntityId) -> Option<&T> {
        let i = self.live_slot(id)?;
        self.states[i].as_ref()?.downcast_ref::<T>()
    }

    /// `f(&mut T, &mut Context<T>)` inside an update; none when the entity is gone (or leased).
    pub fn update_entity<T: 'static, R>(
        &mut self,
        id: EntityId,
        f: impl FnOnce(&mut T, &mut Context<T>) -> R,
    ) -> Option<R> {
        let i = self.live_slot(id)?;
        let mut state = self.states[i].take()?;
        if !state.is::<T>() {
            self.states[i] = Some(state);
            return None;
        }
        self.depth += 1;
        let r = {
            let t = state.downcast_mut::<T>().expect("checked above");
            let mut cx = Context {
                app: self,
                id,
                _t: PhantomData,
            };
            f(t, &mut cx)
        };
        self.states[i] = Some(state);
        self.end_update();
        Some(r)
    }

    /// Marks the entity changed: its observers run and the windows that drew it draw again, when
    /// the update ends.
    pub fn notify(&mut self, id: EntityId) {
        self.notified.push(id);
        self.flush_if_idle();
    }

    pub fn emit<E: 'static>(&mut self, emitter: EntityId, event: E) {
        self.events
            .push((emitter, TypeId::of::<E>(), Rc::new(event)));
        self.flush_if_idle();
    }

    /// `callback` whenever `target` notifies.
    pub fn observe(
        &mut self,
        target: EntityId,
        callback: impl FnMut(&mut App) + 'static,
    ) -> Subscription {
        let mut s = self.subscriptions.borrow_mut();
        let id = s.next_id();
        s.observers
            .insert(id, (target, Rc::new(RefCell::new(callback))));
        self.subscription(id)
    }

    /// `callback` for every `E` that `emitter` emits.
    pub fn subscribe<E: 'static>(
        &mut self,
        emitter: EntityId,
        mut callback: impl FnMut(&E, &mut App) + 'static,
    ) -> Subscription {
        let erased = move |e: &dyn Any, app: &mut App| {
            if let Some(e) = e.downcast_ref::<E>() {
                callback(e, app);
            }
        };
        let mut s = self.subscriptions.borrow_mut();
        let id = s.next_id();
        s.subscribers.insert(
            id,
            (emitter, TypeId::of::<E>(), Rc::new(RefCell::new(erased))),
        );
        self.subscription(id)
    }

    /// Runs when the entity is released.
    pub fn on_release(
        &mut self,
        target: EntityId,
        callback: impl FnOnce(&mut App) + 'static,
    ) -> Subscription {
        let mut s = self.subscriptions.borrow_mut();
        let id = s.next_id();
        s.releases.insert(id, (target, Box::new(callback)));
        self.subscription(id)
    }

    fn subscription(&self, id: u64) -> Subscription {
        Subscription {
            id,
            registry: Rc::downgrade(&self.subscriptions),
        }
    }

    // --- tasks and timers

    fn new_task(&mut self, subscription: Option<u64>, run: Box<dyn FnOnce(&mut App)>) -> TaskId {
        let id = self.next_task;
        self.next_task += 1;
        self.tasks.insert(id, Task { subscription, run });
        id
    }

    /// Runs `f` after `delay` (in an update); cancelled when the returned subscription goes.
    pub fn set_timeout(
        &mut self,
        delay: Duration,
        f: impl FnOnce(&mut App) + 'static,
    ) -> Subscription {
        let sub = self.subscriptions.borrow_mut().next_id();
        let task = self.new_task(Some(sub), Box::new(f));
        self.subscriptions.borrow_mut().timers.insert(sub, task);
        self.platform.post_delayed(delay, task);
        self.subscription(sub)
    }

    /// Runs `f` when the current update ends (or soon, outside one).
    pub fn defer(&mut self, f: impl FnOnce(&mut App) + 'static) {
        self.deferred.push(Box::new(f));
        if self.depth == 0 && self.defer_posted.is_none() {
            let task = self.new_task(None, Box::new(|app| app.defer_posted = None));
            self.defer_posted = Some(task);
            self.platform.post(task);
        }
    }

    /// Runs `f` on the main thread soon (a task posted to the platform), in an update.
    pub fn post(&mut self, f: impl FnOnce(&mut App) + 'static) {
        let task = self.new_task(None, Box::new(f));
        self.platform.post(task);
    }

    /// The host's call for a task the platform was given (`Platform::post`, `post_delayed`).
    pub fn run_task(&mut self, id: TaskId) {
        let dead = std::mem::take(&mut *self.dead_wakers.borrow_mut());
        for t in dead {
            self.wakers.remove(&t);
        }
        if let Some((inner, mut f)) = self.wakers.remove(&id) {
            // A waker's task: its closure, once per wake, while the waker lives.
            let Some(live) = inner.upgrade() else {
                return;
            };
            live.pending.set(false);
            drop(live);
            self.update(|app| f(app));
            if inner.strong_count() > 0 {
                self.wakers.insert(id, (inner, f));
            }
            return;
        }
        let Some(task) = self.tasks.remove(&id) else {
            return;
        };
        if let Some(sub) = task.subscription {
            // A timer runs once; its subscription stays (dropping it then does nothing).
            if self
                .subscriptions
                .borrow_mut()
                .timers
                .remove(&sub)
                .is_none()
            {
                return;
            }
        }
        self.update(|app| (task.run)(app));
    }

    pub fn pending_tasks(&self) -> usize {
        self.tasks.len()
    }

    /// A wake-up a platform's object keeps (a player's callbacks): each `Waker::wake` runs `f`
    /// once soon, in an update; nothing once every clone of the waker is gone.
    pub fn waker(&mut self, f: impl FnMut(&mut App) + 'static) -> Waker {
        let task = self.next_task;
        self.next_task += 1;
        let inner = Rc::new(WakerInner {
            task,
            pending: Cell::new(false),
            platform: Rc::downgrade(&self.platform),
            dead: self.dead_wakers.clone(),
        });
        self.wakers
            .insert(task, (Rc::downgrade(&inner), Box::new(f)));
        Waker { inner }
    }

    /// The closures of wakers still kept (for tests).
    pub fn live_wakers(&self) -> usize {
        self.wakers
            .values()
            .filter(|(w, _)| w.strong_count() > 0)
            .count()
    }

    /// A task that takes a platform's answer: `done` runs with it (in an update) once sent.
    fn answer<T: 'static>(&mut self, done: impl FnOnce(T, &mut App) + 'static) -> Answer<T> {
        let slot: Rc<RefCell<Option<T>>> = Rc::new(RefCell::new(None));
        let kept = slot.clone();
        let task = self.new_task(
            None,
            Box::new(move |app| {
                if let Some(value) = kept.borrow_mut().take() {
                    done(value, app);
                }
            }),
        );
        Answer::new(slot, task)
    }

    // --- clipboard and services

    pub fn write_to_clipboard(&self, text: &str) {
        self.platform.write_clipboard(text);
    }
    pub fn read_from_clipboard(&self) -> Option<String> {
        self.platform.read_clipboard()
    }
    pub fn write_to_primary_selection(&self, text: &str) {
        self.platform.write_primary_selection(text);
    }
    pub fn read_from_primary_selection(&self) -> Option<String> {
        self.platform.read_primary_selection()
    }
    pub fn share(&self, request: &ShareRequest) -> bool {
        self.platform.share(request)
    }
    pub fn open_url(&self, url: &str) -> bool {
        self.platform.open_url(url)
    }
    /// The picture in `bytes` decoded by the platform now (`Platform::decode_image`).
    pub fn decode_image(&self, bytes: &[u8], max_side: i32) -> Option<DecodedImage> {
        self.platform.decode_image(bytes, max_side)
    }
    /// The picture decoded by the platform, `done` later (none: not decoded).
    pub fn decode_image_async(
        &mut self,
        bytes: &[u8],
        max_side: i32,
        done: impl FnOnce(Option<DecodedImage>, &mut App) + 'static,
    ) {
        let answer = self.answer(done);
        let platform = self.platform.clone();
        platform.decode_image_async(bytes, max_side, answer);
    }
    /// Shows the system's file picker, `done` later with the choice (empty: cancelled); false:
    /// none here (`done` never runs).
    pub fn pick_files(
        &mut self,
        request: &FilePickRequest,
        done: impl FnOnce(Vec<String>, &mut App) + 'static,
    ) -> bool {
        let answer = self.answer(done);
        let task = answer.task();
        let platform = self.platform.clone();
        let shown = platform.pick_files(request, answer);
        if !shown {
            self.tasks.remove(&task);
        }
        shown
    }
    pub fn open_media(&self, source: &str) -> Option<Box<dyn MediaPlayer>> {
        self.platform.open_media(source)
    }
    /// The card of `source`, `done` later; false: the platform cannot tell (`done` never runs).
    pub fn probe_media(
        &mut self,
        source: &str,
        done: impl FnOnce(Option<MediaInfo>, &mut App) + 'static,
    ) -> bool {
        let answer = self.answer(done);
        let task = answer.task();
        let platform = self.platform.clone();
        let told = platform.probe_media(source, answer);
        if !told {
            self.tasks.remove(&task);
        }
        told
    }

    // --- windows

    /// Attaches a window to a platform window; the window keeps its root view alive.
    pub fn open_window(&mut self, platform: Box<dyn PlatformWindow>, root: AnyView) -> WindowId {
        self.counts.borrow_mut().retain(root.id);
        let id = WindowId(self.windows.len());
        let window = Window::new(id, platform, root);
        self.windows.push(Some(Box::new(window)));
        id
    }

    /// Closes a window (also from inside its own listeners: it goes once they return).
    pub fn close_window(&mut self, id: WindowId) {
        match self.windows.get_mut(id.0) {
            Some(slot @ Some(_)) => {
                let window = slot.take().expect("matched");
                self.counts.borrow_mut().release(window.root().id);
                drop(window);
                self.flush_if_idle();
            }
            Some(None) => self.closed.push(id),
            None => {}
        }
    }

    pub fn window(&self, id: WindowId) -> Option<&Window> {
        self.windows.get(id.0)?.as_deref()
    }

    pub fn window_ids(&self) -> Vec<WindowId> {
        (0..self.windows.len())
            .filter(|&i| self.windows[i].is_some())
            .map(WindowId)
            .collect()
    }

    /// `f` with the window leased out of the App (and the App), in an update.
    pub fn update_window<R>(
        &mut self,
        id: WindowId,
        f: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> Option<R> {
        let mut window = self.windows.get_mut(id.0)?.take()?;
        self.depth += 1;
        let r = f(&mut window, self);
        if let Some(i) = self.closed.iter().position(|&c| c == id) {
            self.closed.swap_remove(i);
            self.counts.borrow_mut().release(window.root().id);
            drop(window);
        } else {
            self.windows[id.0] = Some(window);
        }
        self.end_update();
        Some(r)
    }

    /// The platform's frame callback: draws the window's frame now.
    pub fn draw_window(&mut self, id: WindowId) {
        self.update_window(id, |w, cx| w.draw(cx));
    }

    /// Input from the platform; whether the window took it.
    pub fn dispatch_input(&mut self, id: WindowId, input: &PlatformInput) -> bool {
        self.update_window(id, |w, cx| w.dispatch_input(input, cx))
            .unwrap_or(false)
    }

    pub fn refresh_windows(&mut self) {
        for w in self.windows.iter_mut().flatten() {
            w.refresh();
        }
    }

    pub fn entity_count(&self) -> usize {
        self.states.iter().filter(|s| s.is_some()).count()
    }

    // --- updates and effects

    /// Every change to entities happens inside an update: effects run when the outermost ends.
    pub fn update<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> R {
        self.depth += 1;
        let r = f(self);
        self.end_update();
        r
    }

    fn flush_if_idle(&mut self) {
        if self.depth == 0 {
            self.update(|_| {});
        }
    }

    fn end_update(&mut self) {
        self.depth -= 1;
        if self.depth > 0 || self.flushing {
            return;
        }
        self.flushing = true;
        self.depth += 1; // effects run inside an update of their own
        self.flush_effects();
        self.depth -= 1;
        self.flushing = false;
    }

    fn take_dropped(&self) -> Vec<EntityId> {
        std::mem::take(&mut self.counts.borrow_mut().dropped)
    }

    fn flush_effects(&mut self) {
        // Effects can cause more effects; until nothing is left (bounded against runaway loops).
        for _ in 0..1000 {
            let cancelled = std::mem::take(&mut self.subscriptions.borrow_mut().cancelled);
            for task in cancelled {
                self.tasks.remove(&task);
                self.platform.cancel(task);
            }
            let dropped = self.take_dropped();
            if self.notified.is_empty()
                && self.events.is_empty()
                && dropped.is_empty()
                && self.deferred.is_empty()
            {
                break;
            }
            if !self.notified.is_empty() {
                let mut notified = std::mem::take(&mut self.notified);
                notified.sort_unstable();
                notified.dedup();
                for id in notified {
                    // Copies: an observer may subscribe or unsubscribe others.
                    let callbacks: Vec<(u64, Callback)> = self
                        .subscriptions
                        .borrow()
                        .observers
                        .iter()
                        .filter(|(_, (t, _))| *t == id)
                        .map(|(&k, (_, cb))| (k, cb.clone()))
                        .collect();
                    for (key, cb) in callbacks {
                        if !self.subscriptions.borrow().observers.contains_key(&key) {
                            continue;
                        }
                        if let Ok(mut cb) = cb.try_borrow_mut() {
                            cb(self);
                        }
                    }
                    for w in self.windows.iter_mut().flatten() {
                        if w.drew_entity(id) {
                            w.refresh();
                        }
                    }
                }
            }
            if !self.events.is_empty() {
                let events = std::mem::take(&mut self.events);
                for (emitter, ty, event) in events {
                    let callbacks: Vec<(u64, EventCallback)> = self
                        .subscriptions
                        .borrow()
                        .subscribers
                        .iter()
                        .filter(|(_, (e, t, _))| *e == emitter && *t == ty)
                        .map(|(&k, (_, _, cb))| (k, cb.clone()))
                        .collect();
                    for (key, cb) in callbacks {
                        if !self.subscriptions.borrow().subscribers.contains_key(&key) {
                            continue;
                        }
                        if let Ok(mut cb) = cb.try_borrow_mut() {
                            cb(&*event, self);
                        }
                    }
                }
            }
            if !self.deferred.is_empty() {
                for f in std::mem::take(&mut self.deferred) {
                    f(self);
                }
            }
            for id in dropped {
                let Some(i) = self.live_slot(id) else {
                    continue;
                };
                if self.counts.borrow().slots[i].1 > 0 {
                    continue; // revived meanwhile
                }
                let releases: Vec<Box<dyn FnOnce(&mut App)>> = {
                    let mut s = self.subscriptions.borrow_mut();
                    let keys: Vec<u64> = s
                        .releases
                        .iter()
                        .filter(|(_, (t, _))| *t == id)
                        .map(|(&k, _)| k)
                        .collect();
                    keys.into_iter()
                        .filter_map(|k| s.releases.remove(&k).map(|(_, f)| f))
                        .collect()
                };
                for f in releases {
                    f(self);
                }
                let state = self.states[i].take();
                {
                    let mut c = self.counts.borrow_mut();
                    let g = &mut c.slots[i].0;
                    *g = g.wrapping_add(1).max(1);
                }
                self.free.push(i);
                drop(state); // may release more handles: they land in `dropped`
            }
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        // Windows first, then entities while their handles still find the counts; nothing more
        // runs.
        self.windows.clear();
        let states = std::mem::take(&mut self.states);
        drop(states);
    }
}

/// The context of an entity's update: the App and the entity's identity. Derefs to the App.
pub struct Context<'a, T: 'static> {
    app: &'a mut App,
    id: EntityId,
    _t: PhantomData<fn() -> T>,
}

impl<T> std::fmt::Debug for Context<'_, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Context<{}>({:#x})", std::any::type_name::<T>(), self.id)
    }
}

impl<T> Deref for Context<'_, T> {
    type Target = App;
    fn deref(&self) -> &App {
        self.app
    }
}

impl<T> DerefMut for Context<'_, T> {
    fn deref_mut(&mut self) -> &mut App {
        self.app
    }
}

impl<T: 'static> Context<'_, T> {
    pub fn entity_id(&self) -> EntityId {
        self.id
    }
    pub fn entity(&self) -> Entity<T> {
        self.app.counts.borrow_mut().retain(self.id);
        Entity {
            id: self.id,
            counts: Rc::downgrade(&self.app.counts),
            _t: PhantomData,
        }
    }
    pub fn weak_entity(&self) -> WeakEntity<T> {
        WeakEntity {
            id: self.id,
            counts: Rc::downgrade(&self.app.counts),
            _t: PhantomData,
        }
    }
    pub fn notify(&mut self) {
        let id = self.id;
        self.app.notify(id);
    }
    pub fn emit<E: 'static>(&mut self, event: E) {
        let id = self.id;
        self.app.emit(id, event);
    }
    pub fn focus_handle(&mut self) -> FocusHandle {
        FocusHandle::new()
    }

    /// A listener for an element's events that calls back into this entity:
    /// `on_click(cx.listener(|this, e: &ClickEvent, window, cx| …))`. Holds the entity weakly;
    /// does nothing once it is gone.
    pub fn listener<E: ?Sized>(
        &self,
        f: impl Fn(&mut T, &E, &mut Window, &mut Context<T>) + 'static,
    ) -> impl Fn(&E, &mut Window, &mut App) + 'static {
        let id = self.id;
        move |e: &E, window: &mut Window, app: &mut App| {
            app.update_entity::<T, _>(id, |t, cx| f(t, e, window, cx));
        }
    }

    /// An action's listener (no event) calling back into this entity.
    pub fn action_listener(
        &self,
        f: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
    ) -> impl Fn(&mut Window, &mut App) + 'static {
        let id = self.id;
        move |window: &mut Window, app: &mut App| {
            app.update_entity::<T, _>(id, |t, cx| f(t, window, cx));
        }
    }

    /// `f(&mut T, &mut Context<T>)` whenever `other` notifies.
    pub fn observe<U: 'static>(
        &mut self,
        other: &Entity<U>,
        mut f: impl FnMut(&mut T, &mut Context<T>) + 'static,
    ) -> Subscription {
        let me = self.id;
        self.app.observe(other.id(), move |app| {
            app.update_entity::<T, _>(me, |t, cx| f(t, cx));
        })
    }

    /// `f(&mut T, &E, &mut Context<T>)` for every `E` that `other` emits.
    pub fn subscribe<U: 'static, E: 'static>(
        &mut self,
        other: &Entity<U>,
        mut f: impl FnMut(&mut T, &E, &mut Context<T>) + 'static,
    ) -> Subscription {
        let me = self.id;
        self.app.subscribe::<E>(other.id(), move |e, app| {
            app.update_entity::<T, _>(me, |t, cx| f(t, e, cx));
        })
    }

    /// `f(&mut T, &mut Context<T>)` after `delay`.
    pub fn set_timeout(
        &mut self,
        delay: Duration,
        f: impl FnOnce(&mut T, &mut Context<T>) + 'static,
    ) -> Subscription {
        let me = self.id;
        self.app.set_timeout(delay, move |app| {
            app.update_entity::<T, _>(me, f);
        })
    }
}

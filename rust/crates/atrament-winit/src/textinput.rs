//! The input method on Wayland through a text-input-v3 of the host's own
//! (`wayland/waylandtextinput.cpp`, ported): winit 0.30's tells the input method no surrounding
//! text and drops delete_surrounding_text (an autocorrection inserts instead of replacing), and
//! no winit release fixes it (0.31 is in beta and accesskit_winit is on 0.30: docs/RUST.md). So on
//! Wayland the host makes its own zwp_text_input_v3 on winit's connection (its own event queue
//! there, as smithay-clipboard does: libwayland sorts the socket's events into the queues, winit
//! reads them, the host dispatches its queue each turn), and winit's own text input is never
//! enabled. Enabled while the window it entered has a focused element taking text; its state —
//! the surrounding text, the caret's rectangle, the content type (`imeedit`) — sent when it
//! changes and once in reply to each `done`; the input method's edits applied at each `done`.

use wayland_backend::client::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_seat, wl_surface};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3, zwp_text_input_v3,
};
use winit::raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};

use crate::imeedit::{ImeEvents, Surrounding};

/// What the queue's events left for the host.
#[derive(Default)]
struct Events {
    /// The surface the text input is on (none: left).
    entered: Option<ObjectId>,
    changed_focus: bool,
    pending: ImeEvents,
    /// Each `done`'s edits, in order.
    done: Vec<ImeEvents>,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Events {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<zwp_text_input_v3::ZwpTextInputV3, ()> for Events {
    fn event(
        s: &mut Self,
        _: &zwp_text_input_v3::ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_text_input_v3::Event;
        match event {
            Event::Enter { surface } => {
                s.entered = Some(surface.id());
                s.changed_focus = true;
            }
            Event::Leave { .. } => {
                s.entered = None;
                s.changed_focus = true;
            }
            Event::PreeditString {
                text,
                cursor_begin,
                cursor_end,
            } => {
                s.pending.preedit = text;
                s.pending.preedit_cursor_begin = cursor_begin;
                s.pending.preedit_cursor_end = cursor_end;
            }
            Event::CommitString { text } => s.pending.commit = text,
            Event::DeleteSurroundingText {
                before_length,
                after_length,
            } => {
                s.pending.delete_before = before_length;
                s.pending.delete_after = after_length;
            }
            Event::Done { .. } => {
                let e = std::mem::take(&mut s.pending);
                s.done.push(e);
            }
            _ => {}
        }
    }
}

delegate_noop!(Events: ignore wl_seat::WlSeat);
delegate_noop!(Events: zwp_text_input_manager_v3::ZwpTextInputManagerV3);

/// What the compositor was told last (enabled).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TextInputState {
    pub surrounding: Surrounding,
    /// Surface-local logical px: x, y, width, height.
    pub cursor: (i32, i32, i32, i32),
    pub content: (u32, u32),
}

/// What a turn brought: the focus came or went, and the edits to apply.
pub(crate) struct Turn {
    pub focus_changed: bool,
    pub done: Vec<ImeEvents>,
}

/// The host's text input on a window's surface.
pub(crate) struct WaylandTextInput {
    conn: Connection,
    queue: EventQueue<Events>,
    events: Events,
    input: zwp_text_input_v3::ZwpTextInputV3,
    surface: ObjectId,
    sent: Option<TextInputState>,
    /// A done applied, its reply (the state's commit) not sent yet.
    reply_due: bool,
}

impl WaylandTextInput {
    /// On `window`'s Wayland connection; none elsewhere (X11) or when the compositor has no
    /// text-input-v3 (winit's input method then, as before).
    pub(crate) fn new(window: &winit::window::Window) -> Option<WaylandTextInput> {
        let RawDisplayHandle::Wayland(d) = window.display_handle().ok()?.as_raw() else {
            return None;
        };
        let RawWindowHandle::Wayland(w) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: the pointer is winit's `wl_display`, alive for as long as the event loop; the
        // text input (and its connection's backend) is dropped with the window's state before the
        // loop closes the display (`Host` drops its windows when `run_app` returns).
        #[allow(unsafe_code)]
        let backend = unsafe { Backend::from_foreign_display(d.display.as_ptr().cast()) };
        let conn = Connection::from_backend(backend);
        let (globals, mut queue) = registry_queue_init::<Events>(&conn).ok()?;
        let qh = queue.handle();
        let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=1, ()).ok()?;
        let manager: zwp_text_input_manager_v3::ZwpTextInputManagerV3 =
            globals.bind(&qh, 1..=1, ()).ok()?;
        let input = manager.get_text_input(&seat, &qh, ());
        // SAFETY: the pointer is winit's `wl_surface` of this window, alive as long as the
        // window; only its id is kept (compared with the surface an `enter` names).
        #[allow(unsafe_code)]
        let surface = unsafe {
            ObjectId::from_ptr(
                wl_surface::WlSurface::interface(),
                w.surface.as_ptr().cast(),
            )
        }
        .ok()?;
        let mut events = Events::default();
        queue.roundtrip(&mut events).ok()?;
        Some(WaylandTextInput {
            conn,
            queue,
            events,
            input,
            surface,
            sent: None,
            reply_due: false,
        })
    }

    /// Whether the text input is on this window's surface.
    pub(crate) fn entered(&self) -> bool {
        self.events.entered.as_ref() == Some(&self.surface)
    }

    /// The queue's events read by winit since the last turn.
    pub(crate) fn turn(&mut self) -> Turn {
        let _ = self.queue.dispatch_pending(&mut self.events);
        let focus_changed = std::mem::take(&mut self.events.changed_focus);
        if focus_changed && !self.entered() {
            self.sent = None;
            self.reply_due = false;
        }
        let done = std::mem::take(&mut self.events.done);
        Turn {
            focus_changed,
            done,
        }
    }

    /// A done was applied: its reply is due with the next state.
    pub(crate) fn applied(&mut self) {
        self.reply_due = true;
    }

    /// The focused element's state (none: no element takes text): sent when enabling, in reply
    /// to a done, and when the text, the selection or the content type differ — not for the
    /// rectangle alone, so a done gets one commit and the input method's serials keep up.
    pub(crate) fn update(&mut self, state: Option<TextInputState>) {
        if !self.entered() {
            return;
        }
        match state {
            None => self.disable(),
            Some(s) => {
                let differs = self
                    .sent
                    .as_ref()
                    .is_none_or(|t| t.surrounding != s.surrounding || t.content != s.content);
                if self.reply_due || differs {
                    self.send(s);
                }
            }
        }
    }

    fn send(&mut self, s: TextInputState) {
        use zwp_text_input_v3::{ContentHint, ContentPurpose};
        if self.sent.is_none() {
            self.input.enable();
        }
        self.input.set_surrounding_text(
            s.surrounding.text.clone(),
            s.surrounding.cursor as i32,
            s.surrounding.anchor as i32,
        );
        self.input.set_content_type(
            ContentHint::from_bits_truncate(s.content.0),
            ContentPurpose::try_from(s.content.1).unwrap_or(ContentPurpose::Normal),
        );
        let (x, y, w, h) = s.cursor;
        self.input.set_cursor_rectangle(x, y, w, h);
        self.input.commit();
        let _ = self.conn.flush();
        self.sent = Some(s);
        self.reply_due = false;
    }

    fn disable(&mut self) {
        if self.sent.take().is_some() {
            self.input.disable();
            self.input.commit();
            let _ = self.conn.flush();
        }
        self.reply_due = false;
    }
}

impl Drop for WaylandTextInput {
    fn drop(&mut self) {
        self.input.destroy();
        let _ = self.conn.flush();
    }
}

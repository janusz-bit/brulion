//! The browser's side of the host (wasm32; `web/webplatform.cpp`, `web/atramentweb.js`): the
//! page's console and query, the clipboard through the async Clipboard API, and a hidden textarea
//! that takes the keyboard while an element takes text — winit's web backend has no input method,
//! so the textarea is where an input method composes and a phone's keyboard types. Its events are
//! queued for the loop (`WebText::take`), which hands them to the app (`webinput`); after each turn
//! the textarea mirrors the focused field again (`WebText::sync`).

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use atrament_base::Rect;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{
    CompositionEvent, Event, HtmlElement, HtmlTextAreaElement, InputEvent, KeyboardEvent,
};

use crate::webinput::{MOD_ALT, MOD_ALT_GRAPH, MOD_CTRL, MOD_META, MOD_SHIFT, TextMirror};

/// A line on the page's console.
pub(crate) fn log(text: &str) {
    web_sys::console::log_1(&text.into());
}

/// A parameter of the page's URL (`?renderer=webgl2`).
pub(crate) fn query_param(name: &str) -> Option<String> {
    let search = web_sys::window()?.location().search().ok()?;
    web_sys::UrlSearchParams::new_with_str(&search)
        .ok()?
        .get(name)
}

/// The text on the system clipboard (the async Clipboard API: the page's user activation allows
/// it; refused silently otherwise).
pub(crate) fn write_clipboard(text: &str) {
    if let Some(w) = web_sys::window() {
        let _ = w.navigator().clipboard().write_text(text);
    }
}

/// The page's look as the media queries say (webinput's bits).
pub(crate) fn appearance_mask() -> u32 {
    use crate::webinput::{APPEARANCE_DARK, APPEARANCE_HIGH_CONTRAST, APPEARANCE_REDUCED_MOTION};
    let Some(w) = web_sys::window() else {
        return 0;
    };
    let matches = |q: &str| w.match_media(q).ok().flatten().is_some_and(|m| m.matches());
    let mut bits = 0;
    if matches("(prefers-color-scheme: dark)") {
        bits |= APPEARANCE_DARK;
    }
    if matches("(prefers-reduced-motion: reduce)") {
        bits |= APPEARANCE_REDUCED_MOTION;
    }
    if matches("(prefers-contrast: more)") || matches("(forced-colors: active)") {
        bits |= APPEARANCE_HIGH_CONTRAST;
    }
    bits
}

/// What the textarea told, in order.
#[derive(Debug)]
pub(crate) enum WebEvent {
    Key {
        down: bool,
        key: String,
        code: String,
        mask: u32,
        repeat: bool,
    },
    /// The textarea's text changed (an `input` event): its value and selection (UTF-16), the
    /// composition's text while composing.
    Edited {
        value: String,
        start: u32,
        end: u32,
        composition: Option<String>,
    },
    /// compositionend: the text committed where it was composed.
    Commit(String),
    /// Enter typed through `input` (insertLineBreak): the field's own.
    Enter,
    /// A `paste` event's text: the clipboard, then ctrl-v.
    Paste(String),
}

struct State {
    events: VecDeque<WebEvent>,
    composing: bool,
    composition: String,
    /// The field's mirror as last given (or as the textarea's edits left it).
    mirror: Option<TextMirror>,
    /// Whether an element takes text (the textarea has the keyboard).
    active: bool,
}

/// The hidden textarea and its listeners (kept as long as the page).
pub(crate) struct WebText {
    area: HtmlTextAreaElement,
    canvas: Option<HtmlElement>,
    state: Rc<RefCell<State>>,
    _listeners: Vec<Closure<dyn FnMut(Event)>>,
}

fn mask(e: &KeyboardEvent) -> u32 {
    (if e.ctrl_key() { MOD_CTRL } else { 0 })
        | (if e.alt_key() { MOD_ALT } else { 0 })
        | (if e.shift_key() { MOD_SHIFT } else { 0 })
        | (if e.meta_key() { MOD_META } else { 0 })
        | (if e.get_modifier_state("AltGraph") {
            MOD_ALT_GRAPH
        } else {
            0
        })
}

impl WebText {
    /// The textarea under the page's body; `wake` asks the loop for a turn.
    pub(crate) fn new(canvas: Option<HtmlElement>, wake: impl Fn() + 'static) -> Option<WebText> {
        let document = web_sys::window()?.document()?;
        let area: HtmlTextAreaElement =
            document.create_element("textarea").ok()?.dyn_into().ok()?;
        area.set_id("atrament-input");
        let _ = area.set_attribute("autocapitalize", "off");
        let _ = area.set_attribute("autocomplete", "off");
        let _ = area.set_attribute("spellcheck", "false");
        let _ = area.set_attribute("aria-hidden", "true");
        let style = area.style();
        // Where the caret is (the candidate window's place), invisible, under the canvas's events.
        for (k, v) in [
            ("position", "fixed"),
            ("left", "0px"),
            ("top", "0px"),
            ("width", "1px"),
            ("height", "1em"),
            ("opacity", "0"),
            ("padding", "0"),
            ("border", "0"),
            ("margin", "0"),
            ("resize", "none"),
            ("overflow", "hidden"),
            ("pointer-events", "none"),
            ("white-space", "pre"),
            ("z-index", "-1"),
        ] {
            let _ = style.set_property(k, v);
        }
        document.body()?.append_child(&area).ok()?;
        let state = Rc::new(RefCell::new(State {
            events: VecDeque::new(),
            composing: false,
            composition: String::new(),
            mirror: None,
            active: false,
        }));
        let wake: Rc<dyn Fn()> = Rc::new(wake);
        let mut listeners = Vec::new();
        let mut listen = |name: &str, f: Box<dyn FnMut(Event)>| {
            let c = Closure::wrap(f);
            let _ = area.add_event_listener_with_callback(name, c.as_ref().unchecked_ref());
            listeners.push(c);
        };
        let push = {
            let (state, wake) = (state.clone(), wake.clone());
            move |e: WebEvent| {
                state.borrow_mut().events.push_back(e);
                wake();
            }
        };
        let push: Rc<dyn Fn(WebEvent)> = Rc::new(push);
        for (name, down) in [("keydown", true), ("keyup", false)] {
            let push = push.clone();
            let state = state.clone();
            listen(
                name,
                Box::new(move |e: Event| {
                    let Some(k) = e.dyn_ref::<KeyboardEvent>() else {
                        return;
                    };
                    if k.is_composing() || k.key_code() == 229 || state.borrow().composing {
                        return; // the input method's: composition and `input` events follow
                    }
                    let shortcut = (k.ctrl_key() || k.meta_key()) && !k.alt_key();
                    if shortcut && k.code() == "KeyV" {
                        return; // the `paste` event brings the text, then ctrl-v
                    }
                    // (Everything else is the app's: the textarea types nothing of its own.)
                    e.prevent_default();
                    push(WebEvent::Key {
                        down,
                        key: k.key(),
                        code: k.code(),
                        mask: mask(k),
                        repeat: k.repeat(),
                    });
                }),
            );
        }
        {
            let state = state.clone();
            listen(
                "compositionstart",
                Box::new(move |_| {
                    let mut s = state.borrow_mut();
                    s.composing = true;
                    s.composition.clear();
                }),
            );
        }
        {
            let state = state.clone();
            listen(
                "compositionupdate",
                Box::new(move |e: Event| {
                    if let Some(c) = e.dyn_ref::<CompositionEvent>() {
                        state.borrow_mut().composition = c.data().unwrap_or_default();
                    }
                }),
            );
        }
        {
            let (state, push, area) = (state.clone(), push.clone(), area.clone());
            listen(
                "compositionend",
                Box::new(move |e: Event| {
                    {
                        let mut s = state.borrow_mut();
                        s.composing = false;
                        s.composition.clear();
                    }
                    let data = e
                        .dyn_ref::<CompositionEvent>()
                        .and_then(|c| c.data())
                        .unwrap_or_default();
                    push(WebEvent::Commit(data));
                    // (The textarea holds the committed text: the mirror follows it.)
                    if let Some(m) = &mut state.borrow_mut().mirror {
                        m.text = area.value();
                    }
                }),
            );
        }
        {
            let (state, push, area) = (state.clone(), push.clone(), area.clone());
            listen(
                "input",
                Box::new(move |e: Event| {
                    let kind = e
                        .dyn_ref::<InputEvent>()
                        .map(|i| i.input_type())
                        .unwrap_or_default();
                    if kind == "insertLineBreak" || kind == "insertParagraph" {
                        push(WebEvent::Enter);
                        return;
                    }
                    let composing = state.borrow().composing
                        || e.dyn_ref::<InputEvent>().is_some_and(|i| i.is_composing());
                    if !composing && kind.contains("Composition") {
                        return; // (the composition's commit: compositionend did it)
                    }
                    let composition = composing.then(|| state.borrow().composition.clone());
                    push(WebEvent::Edited {
                        value: area.value(),
                        start: area.selection_start().ok().flatten().unwrap_or(0),
                        end: area.selection_end().ok().flatten().unwrap_or(0),
                        composition,
                    });
                }),
            );
        }
        {
            let push = push.clone();
            listen(
                "paste",
                Box::new(move |e: Event| {
                    e.prevent_default();
                    let text = e
                        .dyn_ref::<web_sys::ClipboardEvent>()
                        .and_then(|c| c.clipboard_data())
                        .and_then(|d| d.get_data("text/plain").ok())
                        .unwrap_or_default();
                    push(WebEvent::Paste(text));
                }),
            );
        }
        Some(WebText {
            area,
            canvas,
            state,
            _listeners: listeners,
        })
    }

    /// The events since the last turn.
    pub(crate) fn take(&self) -> Vec<WebEvent> {
        self.state.borrow_mut().events.drain(..).collect()
    }

    /// The mirror the textarea holds (what an `Edited` event's change is measured from).
    pub(crate) fn mirror(&self) -> Option<TextMirror> {
        self.state.borrow().mirror.clone()
    }

    /// The textarea after a turn: the keyboard on it while an element takes text (else back on
    /// the canvas), its text the field's mirror, its place the caret's (`caret`, page px) — left
    /// alone while an input method composes in it.
    pub(crate) fn sync(&self, mirror: Option<TextMirror>, caret: Option<Rect>) {
        let mut s = self.state.borrow_mut();
        let active = mirror.is_some();
        let document = web_sys::window().and_then(|w| w.document());
        let focused = document
            .as_ref()
            .and_then(|d| d.active_element())
            .is_some_and(|e| e == **self.area);
        if active != s.active || (active && !focused) {
            s.active = active;
            if active {
                let _ = self.area.focus();
            } else if let Some(c) = &self.canvas {
                let _ = c.focus();
            } else {
                let _ = self.area.blur();
            }
        }
        if s.composing {
            return;
        }
        if let Some(r) = caret {
            let style = self.area.style();
            let _ = style.set_property("left", &format!("{}px", r.left()));
            let _ = style.set_property("top", &format!("{}px", r.top()));
            let _ = style.set_property("height", &format!("{}px", r.height().max(1.0)));
        }
        if mirror == s.mirror {
            return;
        }
        match &mirror {
            Some(m) => {
                if self.area.value() != m.text {
                    self.area.set_value(&m.text);
                }
                let (a, f) = (
                    crate::webinput::byte_to_utf16(&m.text, m.anchor) as u32,
                    crate::webinput::byte_to_utf16(&m.text, m.focus) as u32,
                );
                let _ = self.area.set_selection_range(a.min(f), a.max(f));
            }
            None => self.area.set_value(""),
        }
        s.mirror = mirror;
    }

    /// The mirror as the textarea's edit left it (its text and selection now the field's too).
    pub(crate) fn edited(&self, value: &str, start: usize, end: usize) {
        if let Some(m) = &mut self.state.borrow_mut().mirror {
            m.text = value.to_string();
            m.anchor = start;
            m.focus = end;
        }
    }
}

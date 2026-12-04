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

/// How an event joins the page's queue (and wakes the loop).
pub(crate) type WebPush = Rc<dyn Fn(WebEvent)>;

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
    /// The page's "Enable accessibility" button: the semantic tree mirrored from now on.
    A11yEnable,
    /// The file input's answer for pick request `id` (`pick_files`).
    Picked { id: u64, urls: Vec<String> },
    /// A screen reader's click on a node's element (`focus`: its focus moved there) —
    /// `webaccessibility::dom_node_id`.
    A11yAction { id: String, focus: bool },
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
    push: Rc<dyn Fn(WebEvent)>,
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
            push,
            _listeners: listeners,
        })
    }

    /// How others queue their events among the textarea's (the accessibility layer's).
    pub(crate) fn pusher(&self) -> Rc<dyn Fn(WebEvent)> {
        self.push.clone()
    }

    /// The textarea's element (its name follows the focused node's).
    pub(crate) fn area(&self) -> &HtmlTextAreaElement {
        &self.area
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

/// The semantic tree as the page's hidden DOM (`webaccessibility`; atramentweb.js's `a11y*`): a
/// layer of absolutely placed elements over the canvas, one per node, with its ARIA role, name,
/// states and bounds; offered behind an "Enable accessibility" button (out of sight until the
/// keyboard reaches it, the first thing a screen reader finds), as the C++ does, so a page nobody
/// reads with a screen reader builds no DOM.
pub(crate) struct WebA11y {
    layer: HtmlElement,
    push: Rc<dyn Fn(WebEvent)>,
    nodes: RefCell<std::collections::HashMap<String, A11yElement>>,
    _listeners: Vec<Closure<dyn FnMut(Event)>>,
}

struct A11yElement {
    el: HtmlElement,
    /// Where it is (window px): its children are placed relative to it.
    at: (f32, f32),
    _listeners: [Closure<dyn FnMut(Event)>; 2],
}

fn set_attr(el: &web_sys::Element, name: &str, value: Option<&str>) {
    match value {
        Some(v) if !v.is_empty() => {
            if el.get_attribute(name).as_deref() != Some(v) {
                let _ = el.set_attribute(name, v);
            }
        }
        _ => {
            if el.has_attribute(name) {
                let _ = el.remove_attribute(name);
            }
        }
    }
}

impl WebA11y {
    /// The layer and the enable button (the page's own `#atrament-a11y-enable`, in its language,
    /// else one of ours); keys pressed while a screen reader's focus is on a node go to the app
    /// as the textarea's do.
    pub(crate) fn new(push: Rc<dyn Fn(WebEvent)>) -> Option<WebA11y> {
        let document = web_sys::window()?.document()?;
        let body = document.body()?;
        let layer: HtmlElement = document.create_element("div").ok()?.dyn_into().ok()?;
        layer.set_id("atrament-a11y");
        // The nodes' names are the canvas's text: a page translator must not change them alone.
        let _ = layer.set_attribute("translate", "no");
        let _ = layer.set_attribute(
            "style",
            "position:fixed;left:0;top:0;width:0;height:0;overflow:visible;pointer-events:none;",
        );
        let mut listeners = Vec::new();
        for (name, down) in [("keydown", true), ("keyup", false)] {
            let push = push.clone();
            let c = Closure::wrap(Box::new(move |e: Event| {
                let Some(k) = e.dyn_ref::<KeyboardEvent>() else {
                    return;
                };
                if k.is_composing() || k.key_code() == 229 {
                    return;
                }
                e.prevent_default();
                push(WebEvent::Key {
                    down,
                    key: k.key(),
                    code: k.code(),
                    mask: mask(k),
                    repeat: k.repeat(),
                });
            }) as Box<dyn FnMut(Event)>);
            let _ = layer.add_event_listener_with_callback(name, c.as_ref().unchecked_ref());
            listeners.push(c);
        }
        body.append_child(&layer).ok()?;
        let style = document.create_element("style").ok()?;
        style.set_text_content(Some(
            "#atrament-a11y-enable:not(:focus-visible){position:fixed;left:-10000px;top:0;\
             width:1px;height:1px;overflow:hidden}#atrament-a11y-enable:focus-visible{position:fixed;\
             left:8px;top:8px;z-index:1;padding:8px 12px;font:inherit;background:Canvas;\
             color:CanvasText;outline:2px solid Highlight;outline-offset:2px}",
        ));
        body.append_child(&style).ok()?;
        let button = match document.get_element_by_id("atrament-a11y-enable") {
            Some(b) => b,
            None => {
                let b = document.create_element("button").ok()?;
                b.set_id("atrament-a11y-enable");
                b.set_text_content(Some("Enable accessibility"));
                let _ = body.insert_before(&b, body.first_child().as_ref());
                b
            }
        };
        {
            let (push, b) = (push.clone(), button.clone());
            let c = Closure::wrap(Box::new(move |_: Event| {
                b.remove();
                push(WebEvent::A11yEnable);
            }) as Box<dyn FnMut(Event)>);
            let _ = button.add_event_listener_with_callback("click", c.as_ref().unchecked_ref());
            listeners.push(c);
        }
        Some(WebA11y {
            layer,
            push,
            nodes: RefCell::default(),
            _listeners: listeners,
        })
    }

    fn element(&self, id: &str) -> Option<HtmlElement> {
        if let Some(e) = self.nodes.borrow().get(id) {
            return Some(e.el.clone());
        }
        let document = web_sys::window()?.document()?;
        let el: HtmlElement = document.create_element("div").ok()?.dyn_into().ok()?;
        el.set_id(&format!("atrament-node-{id}"));
        let _ = el.set_attribute(
            "style",
            "position:absolute;margin:0;padding:0;overflow:hidden;color:transparent;\
             font-size:1px;white-space:pre;pointer-events:none;",
        );
        // A screen reader's activation and its focus come back as the app's actions.
        let action = |focus: bool| {
            let (push, id) = (self.push.clone(), id.to_string());
            Closure::wrap(Box::new(move |e: Event| {
                if !focus {
                    // (Its own node's, not every node around it.)
                    e.prevent_default();
                    e.stop_propagation();
                }
                push(WebEvent::A11yAction {
                    id: id.clone(),
                    focus,
                });
            }) as Box<dyn FnMut(Event)>)
        };
        let (click, focus) = (action(false), action(true));
        let _ = el.add_event_listener_with_callback("click", click.as_ref().unchecked_ref());
        let _ = el.add_event_listener_with_callback("focus", focus.as_ref().unchecked_ref());
        self.nodes.borrow_mut().insert(
            id.to_string(),
            A11yElement {
                el: el.clone(),
                at: (0.0, 0.0),
                _listeners: [click, focus],
            },
        );
        Some(el)
    }

    /// The layer after a frame: each row's element made or kept, its attributes and place set,
    /// in tree order under its parent's element (moved only when it is not where it belongs, so a
    /// screen reader sees no change for a frame that changed nothing); elements of nodes gone
    /// removed; the focused node the canvas's active descendant, its name the textarea's.
    pub(crate) fn update(
        &self,
        rows: &[crate::webaccessibility::DomRow],
        canvas: Option<&web_sys::Element>,
        area: Option<&web_sys::Element>,
    ) {
        use crate::webaccessibility::{aria_attributes, relative_origin};
        let mut seen = std::collections::HashSet::new();
        let mut placed: std::collections::HashMap<String, u32> = Default::default();
        let mut focused: Option<(String, String)> = None;
        for (i, row) in rows.iter().enumerate() {
            seen.insert(row.id.clone());
            let Some(el) = self.element(&row.id) else {
                continue;
            };
            let (ox, oy) = relative_origin(rows, i);
            let style = el.style();
            let _ = style.set_property("left", &format!("{}px", row.x - ox));
            let _ = style.set_property("top", &format!("{}px", row.y - oy));
            let _ = style.set_property("width", &format!("{}px", row.width));
            let _ = style.set_property("height", &format!("{}px", row.height));
            for (name, value) in aria_attributes(row) {
                set_attr(&el, name, value.as_deref());
            }
            // Static text is its text.
            if row.role.is_empty() && el.text_content().as_deref() != Some(row.name.as_str()) {
                el.set_text_content(Some(&row.name));
            }
            if let Some(n) = self.nodes.borrow_mut().get_mut(&row.id) {
                n.at = (row.x, row.y);
            }
            let parent_el: HtmlElement = if row.parent.is_empty() {
                self.layer.clone()
            } else {
                self.nodes
                    .borrow()
                    .get(&row.parent)
                    .map_or_else(|| self.layer.clone(), |p| p.el.clone())
            };
            let n = placed.entry(row.parent.clone()).or_insert(0);
            let at = parent_el.children().item(*n);
            *n += 1;
            if at.as_ref().map(|a| a.id()) != Some(el.id()) {
                let _ = parent_el.insert_before(&el, at.as_ref().map(|a| a.unchecked_ref()));
            }
            if row.has('F') {
                focused = Some((el.id(), row.name.clone()));
            }
        }
        self.nodes.borrow_mut().retain(|id, n| {
            let keep = seen.contains(id);
            if !keep {
                n.el.remove();
            }
            keep
        });
        if let Some(c) = canvas {
            set_attr(
                c,
                "aria-activedescendant",
                focused.as_ref().map(|f| f.0.as_str()),
            );
        }
        if let Some(a) = area {
            set_attr(a, "aria-label", focused.as_ref().map(|f| f.1.as_str()));
        }
    }

    /// The nodes now on the page (the check's).
    #[allow(dead_code)]
    pub(crate) fn len(&self) -> usize {
        self.nodes.borrow().len()
    }
}

/// The page's file input for a pick request: shown at once (the page's user activation allows
/// it), its answer — each chosen file's `blob:` URL with its name (`webinput::picked_file_url`),
/// none when cancelled — queued as `WebEvent::Picked`.
pub(crate) fn pick_files(
    options: &crate::webinput::FileInputOptions,
    id: u64,
    push: Rc<dyn Fn(WebEvent)>,
) -> bool {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return false;
    };
    let Some(body) = document.body() else {
        return false;
    };
    let Ok(input) = document
        .create_element("input")
        .map(|e| e.unchecked_into::<web_sys::HtmlInputElement>())
    else {
        return false;
    };
    input.set_type("file");
    input.set_accept(&options.accept);
    input.set_multiple(options.multiple);
    if options.directory {
        let _ = input.set_attribute("webkitdirectory", "");
    }
    input.set_id(&format!("atrament-pick-{id}"));
    let _ = input.set_attribute("style", "display:none");
    if body.append_child(&input).is_err() {
        return false;
    }
    // (Each listener answers once; both go with the input.)
    let done = Rc::new(std::cell::Cell::new(false));
    let answer = {
        let (input, push, done) = (input.clone(), push.clone(), done.clone());
        move |chosen: bool| {
            if done.replace(true) {
                return;
            }
            let mut urls = Vec::new();
            if chosen && let Some(files) = input.files() {
                for i in 0..files.length() {
                    let Some(f) = files.get(i) else { continue };
                    let Ok(url) = web_sys::Url::create_object_url_with_blob(&f) else {
                        continue;
                    };
                    // (web-sys has no binding for it: read as a property.)
                    let relative = js_sys::Reflect::get(&f, &"webkitRelativePath".into())
                        .ok()
                        .and_then(|v| v.as_string())
                        .unwrap_or_default();
                    let name = if relative.is_empty() {
                        f.name()
                    } else {
                        relative
                    };
                    urls.push(crate::webinput::picked_file_url(&url, &name));
                }
            }
            input.remove();
            push(WebEvent::Picked { id, urls });
        }
    };
    let answer = Rc::new(answer);
    for (name, chosen) in [("change", true), ("cancel", false)] {
        let answer = answer.clone();
        let c = Closure::once_into_js(move |_: Event| answer(chosen));
        let _ = input.add_event_listener_with_callback(name, c.unchecked_ref());
    }
    input.click();
    true
}

/// A picture decoded by the browser (`createImageBitmap`: every format it reads), within
/// `max_side`, as premultiplied RGBA; none when the browser cannot read it.
pub(crate) async fn decode_image(
    bytes: &[u8],
    max_side: i32,
) -> Option<atrament_ui::platform::DecodedImage> {
    use crate::webinput::{fit_within, premultiply};
    let window = web_sys::window()?;
    let array = js_sys::Uint8Array::from(bytes);
    let parts = js_sys::Array::of1(&array);
    let blob = web_sys::Blob::new_with_u8_array_sequence(&parts).ok()?;
    let options = web_sys::ImageBitmapOptions::new();
    options.set_premultiply_alpha(web_sys::PremultiplyAlpha::None);
    options.set_color_space_conversion(web_sys::ColorSpaceConversion::None);
    let promise = window
        .create_image_bitmap_with_blob_and_image_bitmap_options(&blob, &options)
        .ok()?;
    let bitmap: web_sys::ImageBitmap = wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .ok()?
        .dyn_into()
        .ok()?;
    let (w, h) = fit_within(bitmap.width() as i32, bitmap.height() as i32, max_side);
    if w <= 0 || h <= 0 {
        return None;
    }
    let canvas = web_sys::OffscreenCanvas::new(w as u32, h as u32).ok()?;
    let cx: web_sys::OffscreenCanvasRenderingContext2d =
        canvas.get_context("2d").ok()??.dyn_into().ok()?;
    cx.draw_image_with_image_bitmap_and_dw_and_dh(&bitmap, 0.0, 0.0, w as f64, h as f64)
        .ok()?;
    bitmap.close();
    let mut pixels = cx
        .get_image_data(0.0, 0.0, w as f64, h as f64)
        .ok()?
        .data()
        .0;
    premultiply(&mut pixels);
    Some(atrament_ui::platform::DecodedImage {
        width: w,
        height: h,
        pixels,
    })
}

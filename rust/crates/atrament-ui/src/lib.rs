//! Atrament's interface layer (`src/atrament/ui`, docs/ATRAMENT.md D4, D10, D13, D14): GPUI's
//! model — an App owning entities and windows, views rendering an element tree for every frame,
//! laid out by atrament-layout, painted into a flat scene that any renderer draws
//! (atrament-raster, atrament-gpu) — with input dispatch (mouse, touch gestures and flings, keys,
//! key bindings and actions with contexts), focus, scrolling, drag and drop, text input with input
//! methods, the controls, and a semantic tree that AccessKit speaks for.

#![forbid(unsafe_code)]
// `!(x < y)` is deliberate where the C++ engine's comparisons are: NaN takes the same path.
#![allow(clippy::neg_cmp_op_on_partial_ord)]
// Listeners are closures over the window and the app: their types say so in full.
#![allow(clippy::type_complexity)]

pub mod accessibility;
pub mod accesskit_bridge;
mod app;
pub mod controls;
mod div;
pub mod edgescroll;
mod element;
mod events;
pub mod frametiming;
pub mod gallery;
mod keymap;
pub mod list;
pub mod overlay;
pub mod platform;
mod style;
pub mod testplatform;
mod text;
pub mod textinput;
mod touch;
mod window;

pub use accessibility::{
    AccessNodeId, AccessibilityAction, AccessibilityActionRequest, AccessibilityEvent,
    AccessibilityEventType, AccessibilityNode, AccessibilityRange, AccessibilityStates,
    AccessibilityTree, Live, Role,
};
pub use app::{
    AnyView, App, Context, Entity, EntityId, FocusHandle, NO_ENTITY, Render, Subscription,
    WeakEntity, WindowId,
};
pub use div::{Canvas, Div, ScrollHandle, ScrollState, TOOLTIP_DELAY, canvas, div};
pub use element::{AnyElement, Element, ElementId, IntoElement, empty};
pub use events::{
    ClickEvent, DispatchPhase, EventTime, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers,
    ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent,
    MouseUpEvent, PinchEvent, PlatformInput, PointerKind, ScrollWheelEvent, TouchPhase,
};
pub use keymap::{KeyBinding, KeyMatch, Keymap};
pub use list::{Img, ObjectFit, img};
pub use overlay::{Anchored, Corner, Fit, anchored};
pub use platform::{
    Answer, CursorStyle, DecodedImage, FilePickKind, FilePickRequest, ImageDecoder, InputHandler,
    InputPurpose, MediaCallbacks, MediaInfo, MediaPlayer, MediaState, Selection, Waker,
};
pub use style::{
    BoxShadow, Style, Styled, TextBackground, TextBackgroundExtent, TextPaintStyle, TextStyle,
    TextStyleRefinement, UnderlineStyle, WhiteSpace, pct, px,
};
pub use text::{
    InlineObject, InlineObjectClick, InlineObjectLongPress, InlineObjectPaint, InlineObjectSize,
    Text, TextLayoutHandle, TextLink, TextSpan, measure_text, resolve_face, text,
};
pub use touch::{FlingCurve, TAP_TIMEOUT, TouchTrace, TouchTraceKind, VelocityTracker};
pub use window::{FrameStats, HitboxBehavior, HitboxId, PathPainter, Window};

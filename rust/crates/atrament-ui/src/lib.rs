//! Atrament's interface layer (`src/atrament/ui`, docs/ATRAMENT.md D4, D10, D13, D14): GPUI's
//! model — an element tree rebuilt for every frame, laid out by atrament-layout, painted into a
//! flat scene that any renderer draws (atrament-raster, atrament-gpu) — with click listeners,
//! focus and a semantic tree that AccessKit speaks for. The first slice of `ui/`: containers
//! (`div`) and text (`text`) over a `Window`; the C++'s lists, text input, controls, keymaps and
//! the app's entities come next.

#![forbid(unsafe_code)]

mod div;
mod element;
pub mod gallery;
mod semantics;
mod text;
mod window;

pub use div::{Div, div};
pub use element::{AnyElement, Element, ElementId, IntoElement};
pub use semantics::{Role, SemanticNode};
pub use text::{Text, text};
pub use window::{FocusHandle, Window};

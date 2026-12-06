//! AI — the port of the C++ core module `ai` (`src/core/ai`).
#![forbid(unsafe_code)]

pub mod ai;
mod lfm3;
pub mod local;
mod localdetail;
pub mod localfmt;
mod localformats;

pub use ai::*;
pub use local::*;

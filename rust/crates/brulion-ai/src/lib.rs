//! AI — the port of the C++ core module `ai` (`src/core/ai`).
#![forbid(unsafe_code)]

pub mod ai;
pub mod cpus;
pub mod gguf;
mod lfm3;
pub mod local;
mod localdetail;
pub mod localfiles;
pub mod localfmt;
mod localformats;
pub mod localrunner;
pub mod ownmodels;

pub use ai::*;
pub use local::*;

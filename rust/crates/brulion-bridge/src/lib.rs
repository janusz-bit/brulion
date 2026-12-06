//! Brulion's bridge between C++ and Rust (docs/RUST.md R9): every `#[cxx::bridge]`, one file per
//! area directly in src/, compiled into the one static library a binary links (`brulion_rust`,
//! cmake/BrulionRust.cmake). Its C++ half — the toolkit facades use (QString ↔ &str, positions,
//! dates, status values) and the host's implementations — is src/core/bridge.
//!
//! Rules (R10, R11): a bridge function never returns `Result` (that would throw in C++) and
//! never lets a panic cross: it returns a status value; a panic aborts the process (profiles'
//! `panic = "abort"`) after the panic hook has logged it through the C++ logger, so the crash
//! report names it. Unsafe code only here, each block with a `// SAFETY:` comment.

pub mod applock;
pub mod appupdate;
pub mod crypto;
pub mod dates;
pub mod fsrsfit;
pub mod host;
pub mod log;
pub mod runtime;
pub mod status;
pub mod syntax;
pub mod text;
pub mod tr;
pub mod uilayout;
pub mod webhook;

//! The core module `crypto` (src/core/crypto) in Rust. So far its hashes (Phase 0's first function
//! in Rust: `crypto::digest` and `crypto::Hasher` are facades over this); HMAC, PBKDF2, HKDF,
//! AES-GCM, AES-SIV and Base64 follow with the module's move (docs/RUST.md, Phase 1).

#![forbid(unsafe_code)]

mod hash;

pub use hash::{Hash, Hasher, digest};

// The C++ half of Rust's tr! (brulion-bridge's src/tr.rs, docs/RUST.md R12): Qt translates Rust's
// interface texts with the catalogs the app loaded. Called from Rust only, on any thread.
#pragma once

#include "rust/cxx.h"

namespace brulion::rs::tr {

/// QCoreApplication::translate(context, text, disambiguation or none), as UTF-8.
rust::String qt_translate(rust::Str context, rust::Str text, rust::Str disambiguation);

} // namespace brulion::rs::tr

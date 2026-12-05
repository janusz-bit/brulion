// The C++ half of Rust's log records (brulion-bridge's src/log.rs): Rust's `log` crate writes into
// Brulion's event log through these, as Qt messages of `brulion.*` categories. Called from Rust
// only, on any thread.
#pragma once

#include "rust/cxx.h"

#include <cstdint>

namespace brulion::rs::log {

/// Whether a message of `level` (the log crate's: 1 error … 5 trace) in `category` is kept.
bool log_enabled(std::uint8_t level, rust::Str category);
/// Error → critical, warn → warning, info → info, debug and trace → debug.
void log_write(std::uint8_t level, rust::Str category, rust::Str message);
/// A Rust panic (the process aborts next): critical in brulion.rust, and the log file written now.
void log_panic(rust::Str message);

} // namespace brulion::rs::log

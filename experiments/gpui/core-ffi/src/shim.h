// The C++ side of brulion-core-ffi (src/lib.rs).
#pragma once

#include "rust/cxx.h"

namespace brulion_ffi {
struct FfiBlock;
rust::Vec<FfiBlock> parse_note(rust::Str path, rust::Str content);
} // namespace brulion_ffi

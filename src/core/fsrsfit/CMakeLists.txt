# fsrsfit — FSRS-6's parameters fitted to the flashcards' review log (fsrsfit.h). Pure and
# GUI-free. A facade over brulion-fsrsfit (Rust, docs/RUST.md): the module changes in rust/crates only.
brulion_add_core_module(fsrsfit
    SOURCES
        fsrsfit.h fsrsfit.cpp
    RUST)

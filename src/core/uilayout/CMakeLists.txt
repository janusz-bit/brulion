# uilayout — the interface's layout as text (docs/NOTEBOOK-SETTINGS.md "The layout language"): the
# calls read into places and items (with warnings), printed back, found in a note's block. Pure.
# A facade over brulion-uilayout (Rust, docs/RUST.md): the module changes in rust/crates only.
brulion_add_core_module(uilayout
    SOURCES
        uilayout.h uilayout.cpp
    RUST)

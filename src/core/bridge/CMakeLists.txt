# bridge — the C++ half of the bridge to Rust (docs/RUST.md, Phase 0; rust/crates/brulion-bridge):
# the toolkit facades use (QString ↔ &str: qstring.h; positions: text.h; QDate ↔ jiff: dates.h;
# status values: status.h), the C++ Rust calls (Rust's log records into the event log:
# logsink.h; tr!'s translator: translate.h; the host's HTTP, clock and processes for
# brulion-host's traits: hostffi.h, host.h) and installRust() (runtime.h), plus the C++ cxx
# generates for every #[cxx::bridge] and the Rust static library itself (brulion_rust,
# cmake/BrulionRust.cmake). A module whose implementation is Rust links this through
# brulion_add_core_module(… RUST).
brulion_add_core_module(bridge
    SOURCES
        qstring.h
        status.h
        dates.h dates.cpp
        text.h text.cpp
        logsink.h logsink.cpp
        translate.h translate.cpp
        hostffi.h
        host.h host.cpp
        runtime.h runtime.cpp
        # tr!'s texts for lupdate (scripts/rust-tr.py writes it).
        trtexts.cpp
    DEPS log
    QT Network)
brulion_add_rust_bridge(brulion_core_bridge)

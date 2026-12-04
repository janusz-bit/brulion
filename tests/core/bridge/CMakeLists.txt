# The bridge to Rust (src/core/bridge, rust/crates/brulion-bridge): its toolkit, Rust's log records
# and tr!, the host's clock, HTTP and processes in round trips from Rust (tst_bridge.cpp).
brulion_add_test(tst_bridge SOURCES tst_bridge.cpp LIBS brulion_core_bridge Qt6::Network)

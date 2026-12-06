brulion_add_test(tst_syntax_luau SOURCES tst_syntax_luau.cpp LIBS brulion_core_syntax)
# The C++ implementation (a frozen copy, the oracle) against Rust's and the facade's (R6).
brulion_add_test(tst_syntax_differential SOURCES tst_syntax_differential.cpp
    LIBS brulion_core_syntax brulion_core_bridge)

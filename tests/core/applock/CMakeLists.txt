brulion_add_test(tst_applock SOURCES tst_applock.cpp LIBS brulion_core_applock)
# The C++ implementation (a frozen copy, the oracle) against Rust's and the facade's (R6).
brulion_add_test(tst_applock_differential SOURCES tst_applock_differential.cpp
    LIBS brulion_core_applock brulion_core_bridge)

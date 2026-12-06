# Tests of the fsrsfit module: the review log's lines, FSRS-6's formulas, fits of simulated learners.
brulion_add_test(tst_fsrsfit SOURCES tst_fsrsfit.cpp LIBS brulion_core_fsrsfit)
# The C++ implementation (a frozen copy, the oracle) against Rust's and the facade's (R6).
brulion_add_test(tst_fsrsfit_differential SOURCES tst_fsrsfit_differential.cpp
    LIBS brulion_core_fsrsfit brulion_core_bridge)

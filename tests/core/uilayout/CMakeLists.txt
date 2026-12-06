# The interface's layout as text (brulion_core_uilayout): places, groups, hidden items, warnings with
# line numbers, printing back, a note's block.
brulion_add_test(tst_uilayout SOURCES tst_uilayout.cpp LIBS brulion_core_uilayout)
# The C++ implementation (a frozen copy, the oracle) against Rust's and the facade's (R6).
brulion_add_test(tst_uilayout_differential SOURCES tst_uilayout_differential.cpp
    LIBS brulion_core_uilayout brulion_core_bridge)

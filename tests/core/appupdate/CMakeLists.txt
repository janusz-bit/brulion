brulion_add_test(tst_appupdate SOURCES tst_appupdate.cpp ../../app/minihttpserver.h
    LIBS brulion_core_appupdate Qt6::Network)
# The C++ implementation (a frozen copy, the oracle) against Rust's and the facade's (R6).
brulion_add_test(tst_appupdate_differential SOURCES tst_appupdate_differential.cpp
    LIBS brulion_core_appupdate brulion_core_bridge Qt6::Network)

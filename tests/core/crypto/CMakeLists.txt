brulion_add_test(tst_crypto SOURCES tst_crypto.cpp LIBS brulion_core_crypto)
# SHA-2 by BearSSL against Rust's, through the bridge and the facade (R6).
brulion_add_test(tst_crypto_differential SOURCES tst_crypto_differential.cpp
    LIBS brulion_core_crypto brulion_core_bridge brulion_bearssl)

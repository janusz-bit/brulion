brulion_add_test(tst_paths SOURCES tst_paths.cpp LIBS brulion_core_util)
brulion_add_test(tst_unicode SOURCES tst_unicode.cpp LIBS brulion_core_util)
brulion_add_test(tst_strings SOURCES tst_strings.cpp LIBS brulion_core_util)
# parseColor / colorHex (colors.h) against QColor: this test alone links QtGui.
brulion_add_test(tst_colors SOURCES tst_colors.cpp LIBS brulion_core_util Qt6::Gui)

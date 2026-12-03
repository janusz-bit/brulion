brulion_add_test(tst_paths SOURCES tst_paths.cpp LIBS brulion_core_util)
brulion_add_test(tst_unicode SOURCES tst_unicode.cpp LIBS brulion_core_util)
brulion_add_test(tst_strings SOURCES tst_strings.cpp LIBS brulion_core_util)
# parseColor / colorHex (colors.h) against QColor: this test alone links QtGui.
brulion_add_test(tst_colors SOURCES tst_colors.cpp LIBS brulion_core_util Qt6::Gui)
# readPictureHeader (pictureheader.h) against QImageReader's size and transformation: pictures Qt
# writes, a hand-made GIF, truncated and broken headers; this test links QtGui for the comparison.
brulion_add_test(tst_pictureheader SOURCES tst_pictureheader.cpp LIBS brulion_core_util Qt6::Gui)
# Pixels (pixels.h) against QImage's scaling, turning, painting and conversions: links QtGui.
brulion_add_test(tst_pixels SOURCES tst_pixels.cpp LIBS brulion_core_util Qt6::Gui)

# The core module docscan: the page found on synthetic photos, the perspective, the straightened
# page and the scan's looks (tst_docscan.cpp).
brulion_add_test(tst_docscan SOURCES tst_docscan.cpp LIBS brulion_core_docscan)
brulion_add_test(tst_docscan_pdf SOURCES tst_docscan_pdf.cpp LIBS brulion_core_docscan)

# The photo and scan area (library brulion_scan, src/app/scan): photos read upright, pictures and
# the core's pixels, pages as JPEG, a scan of pages (ScanSession: corners found and moved, looks,
# the PDF read back by this build's renderer where there is one), resumed in a new session.
brulion_add_test(tst_scansession SOURCES tst_scansession.cpp LIBS brulion_scan brulion_platform)

# brulion_scan — a document photographed and scanned (docs/UI.md "Photo and scan"): photos read
# upright and turned into the core's pixel buffers and back (scanimage.h), and one scan of one or
# more pages (scansession.h: ScanSession — the corners found and moved, the pages straightened in
# their look, the PDF written), kept in a folder of the cache so a scan outlives the app's process.
# The page finding, straightening and the PDF are the core module docscan's. A static library so
# tests/app/scan links it without the app; the app's QML module registers ScanSession through
# scanqml.h, the shell's Workspace.camera uses a scan's folder.
qt_add_library(brulion_scan STATIC
    scanimage.h scanimage.cpp
    scansession.h scansession.cpp
)
target_include_directories(brulion_scan PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
target_link_libraries(brulion_scan PUBLIC Qt6::Core Qt6::Gui brulion_core_docscan)
qt_extract_metatypes(brulion_scan)
brulion_set_warnings(brulion_scan)

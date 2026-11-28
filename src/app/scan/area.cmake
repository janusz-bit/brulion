# Photo and scan area of the app (included by src/app/CMakeLists.txt in its scope, so relative
# paths are relative to src/app): a document photographed and scanned into a PDF (docs/UI.md "Photo
# and scan") — the brulion_scan library (scan/CMakeLists.txt), its QML registration (scan/scanqml.h:
# ScanSession) and the scan view (qml/scan/ScanView.qml: the corners dragged, the pages, Save),
# opened by the editor's "/Scan" (qml/editor/EditorDialogs.qml) and by the shell for a scan whose
# photo came to a new process (qml/shell/AppShell.qml). The camera is the shell's Workspace.camera.
# Included before the shell's area (sorted): Workspace links brulion_scan.
add_subdirectory(scan)
target_link_libraries(brulion PRIVATE brulion_scan)
# The generated QML type registration includes the scan's headers by file name.
target_include_directories(brulion PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/scan)
target_sources(brulion PRIVATE scan/scanqml.h)
qt_target_qml_sources(brulion
    QML_FILES
        qml/scan/ScanView.qml
)

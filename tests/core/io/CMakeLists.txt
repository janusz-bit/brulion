# Tests of the io module (brulion_core_io): archives and formats, HTML -> Markdown, every importer
# and exporter (the Pandoc one also through pandoc itself when it is installed, DOCX through
# LibreOffice), the paper documents (PDF, DOCX, printing) and the Logseq round trip. QTEST_MAIN with the offscreen platform (QtGui is used for QTextDocument). iotest.h
# holds shared helpers (fixtures built in code, a tiny tar writer).
foreach(_t formats html htmldom import logseq import_apps import_ics import_mstodo import_csv pandoc robust tablecsv tablecells)
    # (Qt6::Gui for the tests alone: iotest.h's shownText() renders the editor's HTML with
    # QTextDocument as the app shows it; the io library links no QtGui.)
    brulion_add_test(tst_io_${_t} SOURCES tst_io_${_t}.cpp iotest.h LIBS brulion_core_io Qt6::Gui)
endforeach()
# DOCX without a picture preparer: QtCore only (no QtGui linked), as the CLI or an entry without
# QtGui writes it.
brulion_add_test(tst_io_docx SOURCES tst_io_docx.cpp LIBS brulion_core_io)
# The exporters with the paper documents (brulion_core_io_paper: PDF, DOCX, printing).
foreach(_t export paper)
    brulion_add_test(tst_io_${_t} SOURCES tst_io_${_t}.cpp iotest.h LIBS brulion_core_io_paper)
endforeach()
# Trilium: real exports of Trilium servers (fixtures/trilium, see its README) plus synthetic ones.
brulion_add_test(tst_io_import_trilium SOURCES tst_io_import_trilium.cpp iotest.h LIBS brulion_core_io Qt6::Gui)
target_compile_definitions(tst_io_import_trilium
    PRIVATE BRULION_TRILIUM_FIXTURES="${CMAKE_CURRENT_SOURCE_DIR}/fixtures/trilium")
# OneNote and Apple Notes (with the SQLite reader under it): fixtures/applenotes is a
# group.com.apple.notes folder built by its make-fixture.py.
brulion_add_test(tst_io_import_notes SOURCES tst_io_import_notes.cpp iotest.h LIBS brulion_core_io Qt6::Gui)
target_compile_definitions(tst_io_import_notes
    PRIVATE BRULION_APPLENOTES_FIXTURES="${CMAKE_CURRENT_SOURCE_DIR}/fixtures/applenotes")

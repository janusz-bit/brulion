# io — import from other apps and export to other formats (docs/ARCHITECTURE.md): importers
# (Obsidian, Logseq, Notion, Evernote, Google Keep, Microsoft To Do (Graph JSON), Joplin,
# Simplenote, Roam, Trilium, Bear, Markdown, HTML, iCalendar), exporters (Markdown / Obsidian / Logseq ZIP, HTML site, single
# HTML, Pandoc Markdown, JSON, iCalendar, OPML, CSV tasks), ZIP via vendored miniz, tar, CSV, iCalendar,
# HTML <-> Markdown, the clipboard's HTML of copied blocks; ```mermaid diagrams and ```chart charts as SVG
# in HTML (diagram, chart); one table as CSV and back (tablecsv.h, calc); DOCX (written here from the
# paper HTML: paperhtml_p.h, its pictures through io/paperpicture.h's preparer); paper documents
# (paper.h): PDF (QPdfWriter) and printing on any paged device.
# Public headers: io.h (overview) and the headers it includes; internal headers end in _p.h.
# Two libraries: brulion_core_io links QtCore and QtNetwork only (M5: no QtGui in the core; the
# HTML conversions read the own parser, htmldom.h; DOCX too), brulion_core_io_paper the paper
# documents (QtGui: QTextDocument laid out and painted, QPdfWriter, QImage's picture preparer) — the
# "pdf" exporter and the preparer registered by registerPaperExporters() (paper.h).
if(NOT TARGET brulion_miniz)
    add_subdirectory(${PROJECT_SOURCE_DIR}/3rdparty/miniz ${CMAKE_BINARY_DIR}/3rdparty/miniz)
endif()

brulion_add_core_module(io
    SOURCES
        io.h
        files.h files.cpp
        messages_p.h
        zip.h zip.cpp staging_p.h
        tar.h tar.cpp
        csv.h csv.cpp
        tablecsv.h tablecsv.cpp
        tablecells.h tablecells.cpp
        ical.h ical.cpp
        htmldom.h htmldom.cpp htmlmarkdown.h htmlmarkdown.cpp htmlutil_p.h htmlmath_p.h htmlmath.cpp
        links_p.h links.cpp
        logseq_p.h logseq.cpp
        importer.h importer.cpp importers_p.h
        importutil_p.h importutil.cpp
        import_tree.cpp
        import_logseq.cpp
        import_notion.cpp
        import_evernote.cpp
        import_keep.cpp
        import_mstodo.cpp
        import_joplin.cpp
        import_simplenote.cpp
        import_roam.cpp
        import_trilium.cpp trilium_p.h trilium.cpp
        import_html.cpp
        import_ics.cpp
        csvimport.h csvimport_p.h csvimport.cpp
        import_csv.cpp
        import_todoist.cpp
        import_onenote.cpp
        import_applenotes.cpp
        sqlitereader_p.h sqlitereader.cpp
        protobuf_p.h protobuf.cpp
        exporter.h exporter.cpp exporters_p.h
        exportutil_p.h exportutil.cpp
        rendercommon_p.h rendercommon.cpp
        htmlrender_p.h htmlrender.cpp
        pandocrender_p.h pandocrender.cpp
        clipboardhtml.h clipboardhtml.cpp
        export_markdown.cpp
        export_logseq.cpp
        export_html.cpp
        export_pandoc.cpp
        export_data.cpp
        papersize.h papersize.cpp
        paperpicture.h paperpicture.cpp
        picturefile_p.h picturefile.cpp
        paperhtml_p.h paperhtml.cpp
        docx_p.h docx.cpp export_docx.cpp
    DEPS util text dates markdown index notebook dataview drawing diagram calc chart canvas)
target_link_libraries(brulion_core_io PRIVATE brulion_miniz)

# The paper documents: io's exporter "pdf", printing and QImage's picture preparer, over QtGui.
qt_add_library(brulion_core_io_paper STATIC
    paper.h export_paper.cpp
    paperdoc_p.h paperdoc.cpp)
target_link_libraries(brulion_core_io_paper PUBLIC brulion_core_io Qt6::Gui)
brulion_set_warnings(brulion_core_io_paper)
target_link_libraries(brulion_core INTERFACE brulion_core_io_paper)

# M5's line: brulion_core_io links no QtGui — not directly, nor through a module it depends on
# (configure fails).
function(_brulion_io_no_gui target)
    get_target_property(_links ${target} LINK_LIBRARIES)
    if(NOT _links)
        get_target_property(_links ${target} INTERFACE_LINK_LIBRARIES)
    endif()
    foreach(_dep IN LISTS _links)
        if(_dep STREQUAL "Qt6::Gui" OR _dep STREQUAL "Qt::Gui")
            message(FATAL_ERROR "brulion_core_io links Qt6::Gui through ${target} (M5: QtCore and QtNetwork only)")
        endif()
        if(_dep MATCHES "^brulion_core_" AND TARGET ${_dep})
            _brulion_io_no_gui(${_dep})
        endif()
    endforeach()
endfunction()
_brulion_io_no_gui(brulion_core_io)

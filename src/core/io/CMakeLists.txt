# io — import from other apps and export to other formats (docs/ARCHITECTURE.md): importers
# (Obsidian, Logseq, Notion, Evernote, Google Keep, Microsoft To Do (Graph JSON), Joplin,
# Simplenote, Roam, Trilium, Bear, Markdown, HTML, iCalendar), exporters (Markdown / Obsidian / Logseq ZIP, HTML site, single
# HTML, Pandoc Markdown, JSON, iCalendar, OPML, CSV tasks), ZIP via vendored miniz, tar, CSV, iCalendar,
# HTML <-> Markdown, the clipboard's HTML of copied blocks; ```mermaid diagrams and ```chart charts as SVG
# in HTML (diagram, chart); one table as CSV and back (tablecsv.h, calc); paper documents (paper.h):
# PDF (QPdfWriter), DOCX (written here) and printing on any paged device.
# Public headers: io.h (overview) and the headers it includes; internal headers end in _p.h.
# QtGui is used for QTextDocument (HTML parsing, the paper documents) and QPdfWriter.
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
        paper.h export_paper.cpp
        paperdoc_p.h paperdoc.cpp
        docx_p.h docx.cpp
    DEPS util text dates markdown index notebook dataview drawing diagram calc chart canvas
    QT Gui)
target_link_libraries(brulion_core_io PRIVATE brulion_miniz)

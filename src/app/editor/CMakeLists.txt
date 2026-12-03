# brulion_editor — the C++ side of the block editor (docs/UI.md "The block editor"): BlockListModel,
# PageController (+ DayClock: the date for every open page; LazyHtmlMimeData: a copy's HTML rendered
# on request; StreamSelection: a selection over several days of the journal stream), MarkdownHighlighter (its rules
# the pure function of markdownstyles.h, QtCore only: also the Atrament editor's input), RichTextPills (the
# rounded chips of the rendered text), LinkPreview (what a link's hover preview shows), SuggestionModel,
# EditorInput (TextEdit text and input-method helpers), SourceTextSync (source mode: the TextEdit's
# edits handed to PageController one at a time), SpellCheck (spell checking on a worker thread:
# the core module spell over the platform's backends, src/platform/spellbackends.h), QueryResultModel
# (live ```query results), ViewResultModel (database views: ```query with view:, ```base, .base files), RowHeightTree, ScrollAnchor and PageRows (one item per page: the rows'
# heights, the scroll position as a row and an offset), the pure helpers of blocktext.h and the
# in-memory FakeEditorHost (playground, tests; queries run on the real index module), MermaidView
# (a ```mermaid block drawn by the core module diagram), ChartView (a ```chart block: core module chart),
# VimSession (Vim keys: the core module vim over the page's blocks — VimPageBuffer — or source mode's
# text — VimSourceBuffer; docs/UI.md "Vim mode").
# A static library so tests/app/editor links it without the app; the app's QML module "Brulion"
# registers the classes through QML_FOREIGN wrappers (editorforeign.h, included by area.cmake),
# which needs the metatypes extracted below.

# EditorHost (editorhost.h, the contract between the editor and the shell) is a header-only
# QObject interface whose moc output must be compiled exactly once: the tiny library
# brulion_editorhost provides it, with the picture size helper both sides use (picturesize.h:
# the editor for local files, the shell's Workspace for the browser's data: URLs; whether an SVG
# is a drawing, by the core module drawing) and one task clock at a time (taskhelpers.h). The editor area
# is included before the shell's, which reuses this target (src/app/shell/area.cmake defines the
# same one only when it is missing).
if(NOT TARGET brulion_editorhost)
    qt_add_library(brulion_editorhost STATIC ${CMAKE_CURRENT_SOURCE_DIR}/editorhost.h
        ${CMAKE_CURRENT_SOURCE_DIR}/picturesize.h ${CMAKE_CURRENT_SOURCE_DIR}/picturesize.cpp
        ${CMAKE_CURRENT_SOURCE_DIR}/taskhelpers.h ${CMAKE_CURRENT_SOURCE_DIR}/taskhelpers.cpp)
    target_include_directories(brulion_editorhost PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
    target_link_libraries(brulion_editorhost PUBLIC Qt6::Core PRIVATE Qt6::Gui brulion_core_drawing brulion_core_util brulion_platform
        brulion_core_markdown brulion_core_notebook)
    qt_extract_metatypes(brulion_editorhost)
    brulion_set_warnings(brulion_editorhost)
endif()

# brulion_editor_model — the editor's model without Qt Quick or QML (docs/ATRAMENT.md "M5, step
# 2"): BlockListModel, PageController and what they use, the result models, the rows' heights and
# the scroll anchor, the selection over days, the spell marks, the pure helpers. It links no Qt
# Quick and no QML, so an include of either fails to compile here; the editor drawn by Atrament
# (PageView) needs only this. brulion_editor (the QML editor's items and bridges) links it.
qt_add_library(brulion_editor_model STATIC
    blocktext.h blocktext.cpp
    blockmargin.h blockmargin.cpp
    inputrules.h inputrules.cpp
    blockrender_p.h
    blocklistmodel.h blocklistmodel.cpp blocklistmodel_transclusions.cpp
    queryhost.h
    queryresultmodel.h queryresultmodel.cpp
    viewresultmodel.h viewresultmodel.cpp
    pagecontroller.h pagecontroller.cpp pagecontroller_selection.cpp pagecontroller_properties.cpp
    pagecontroller_find.cpp pagecontroller_vim.cpp
    vimpagebuffer.h vimpagebuffer.cpp
    vimsourcetext.h
    diagramwords.h diagramwords.cpp
    vimsession.h vimsession.cpp
    notefind.h notefind.cpp
    lazyhtmlmimedata.h lazyhtmlmimedata.cpp
    streamselection.h streamselection.cpp
    blockmove.h blockmove.cpp
    streamfind.h streamfind.cpp
    dayclock.h dayclock.cpp
    markdownstyles.h markdownstyles.cpp
    spellcheck.h spellcheck.cpp
    spellmarks.h spellmarks.cpp
    richtext_p.h
    renderedtextref.h
    rowheighttree.h rowheighttree.cpp
    scrollanchor.h scrollanchor.cpp
    pagerows.h pagerows.cpp
    suggestionmodel.h suggestionmodel.cpp
    undostack.h undostack.cpp
    fakeeditorhost.h fakeeditorhost.cpp
)
target_include_directories(brulion_editor_model PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
target_link_libraries(brulion_editor_model
    PUBLIC Qt6::Core Qt6::Gui brulion_editorhost brulion_core_markdown brulion_core_spell brulion_core_vim
           brulion_core_diagram brulion_core_chart brulion_platform
    PRIVATE brulion_core_calc brulion_core_dates brulion_core_text brulion_core_util brulion_core_index
            brulion_core_webpicture brulion_core_drawing
            brulion_core_notebook brulion_core_stats brulion_core_syntax brulion_core_views brulion_core_media
            brulion_core_io)
if(TARGET brulion_core_sync)
    target_link_libraries(brulion_editor_model PRIVATE brulion_core_sync)
    target_compile_definitions(brulion_editor_model PRIVATE BRULION_EDITOR_HAVE_SYNC_MERGE=1)
endif()
qt_extract_metatypes(brulion_editor_model)
brulion_set_warnings(brulion_editor_model)

# A build without Qt Quick (the browser's page probe, docs/ATRAMENT.md "M5 in the browser", step 2):
# the model and the editor drawn by Atrament only.
if(NOT TARGET Qt6::Quick)
    if(TARGET brulion_atrament_ui)
        add_subdirectory(atrament)
    endif()
    return()
endif()

qt_add_library(brulion_editor STATIC
    blockrowdata.h blockrowdata.cpp
    resultmodels_qml.h
    vimsession_qml.h vimsourcebuffer.h vimsourcebuffer.cpp
    markdownhighlighter.h markdownhighlighter.cpp
    richtextpills.h richtextpills.cpp
    richtextlinks.h richtextlinks.cpp
    renderedtextitem.h renderedtextitem.cpp
    hostedrow.h hostedrow.cpp
    pageitem.h pageitem.cpp
    journaldayitem.h journaldayitem.cpp
    linkpreview.h linkpreview.cpp
    editorinput.h editorinput.cpp
    sourceinputrules.h sourceinputrules.cpp
    sourcetextsync.h sourcetextsync.cpp
    mermaidview.h mermaidview.cpp
    chartview.h chartview.cpp
    blockviews.h blockviews.cpp
)
target_include_directories(brulion_editor PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
target_link_libraries(brulion_editor
    PUBLIC Qt6::Core Qt6::Gui Qt6::Quick brulion_editor_model brulion_editorhost brulion_core_markdown brulion_core_spell
    PRIVATE brulion_core_calc brulion_core_dates brulion_core_text brulion_core_util brulion_core_index
            brulion_core_webpicture brulion_core_drawing
            brulion_core_notebook brulion_core_stats brulion_core_syntax brulion_core_views brulion_core_media
    PUBLIC brulion_core_diagram brulion_core_chart
    PRIVATE brulion_core_io
    PUBLIC brulion_core_vim)
# External changes while the page has unsaved edits are merged three-way with sync::merge3 when
# the sync module is part of the build (otherwise the local text is kept and a conflict flagged).
if(TARGET brulion_core_sync)
    target_link_libraries(brulion_editor PRIVATE brulion_core_sync)
    target_compile_definitions(brulion_editor PRIVATE BRULION_EDITOR_HAVE_SYNC_MERGE=1)
endif()
# The browser's file picker for pictures (platform/wasm/wasmfiles.h in the browser build; the
# picked files' type, platform/pickedfiles.h, everywhere: PageController::pictureReceiver()).
target_link_libraries(brulion_editor PRIVATE brulion_platform)
qt_extract_metatypes(brulion_editor)
brulion_set_warnings(brulion_editor)

# The editor drawn by Atrament (PageView; docs/ATRAMENT.md M2), where Atrament and its Qt Quick host
# are built.
if(TARGET brulion_atrament_ui AND TARGET brulion_atrament_qt)
    add_subdirectory(atrament)
endif()

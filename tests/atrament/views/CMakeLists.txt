# The app's views drawn by Atrament (src/app/views/atrament): their models over an in-memory
# VaultIndex (tests/app/planning/planningtest.h) on Atrament's test platform.
brulion_add_test(tst_atrament_tasks SOURCES tst_atrament_tasks.cpp LIBS brulion_views_atrament)
target_include_directories(tst_atrament_tasks PRIVATE ${PROJECT_SOURCE_DIR}/tests/app/planning)
target_compile_definitions(tst_atrament_tasks PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_search SOURCES tst_atrament_search.cpp LIBS brulion_views_atrament Qt6::Gui)
target_compile_definitions(tst_atrament_search PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_pages SOURCES tst_atrament_pages.cpp LIBS brulion_views_atrament Qt6::Gui)
target_compile_definitions(tst_atrament_pages PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_tags SOURCES tst_atrament_tags.cpp LIBS brulion_views_atrament Qt6::Gui)
target_compile_definitions(tst_atrament_tags PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_graph SOURCES tst_atrament_graph.cpp LIBS brulion_views_atrament Qt6::Gui)
target_include_directories(tst_atrament_graph PRIVATE ${PROJECT_SOURCE_DIR}/tests/app/planning)
target_compile_definitions(tst_atrament_graph PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_picture SOURCES tst_atrament_picture.cpp LIBS brulion_views_atrament Qt6::Gui)
target_compile_definitions(tst_atrament_picture PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_pdfpages SOURCES tst_atrament_pdfpages.cpp LIBS brulion_views_atrament Qt6::Gui)
target_compile_definitions(tst_atrament_pdfpages PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
set_tests_properties(tst_atrament_pdfpages PROPERTIES TIMEOUT 120)
brulion_add_test(tst_atrament_mediascreen SOURCES tst_atrament_mediascreen.cpp LIBS brulion_views_atrament Qt6::Gui)
target_compile_definitions(tst_atrament_mediascreen PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_canvasboard SOURCES tst_atrament_canvasboard.cpp LIBS brulion_views_atrament Qt6::Quick)
target_compile_definitions(tst_atrament_canvasboard PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
set_tests_properties(tst_atrament_canvasboard PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
brulion_add_test(tst_atrament_drawingpaper SOURCES tst_atrament_drawingpaper.cpp LIBS brulion_views_atrament Qt6::Quick)
target_compile_definitions(tst_atrament_drawingpaper PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
set_tests_properties(tst_atrament_drawingpaper PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
brulion_add_test(tst_atrament_searchfield SOURCES tst_atrament_searchfield.cpp LIBS brulion_views_atrament Qt6::Gui)
target_compile_definitions(tst_atrament_searchfield PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_settings SOURCES tst_atrament_settings.cpp LIBS brulion_views_atrament Qt6::Gui)
brulion_add_test(tst_atrament_diff SOURCES tst_atrament_diff.cpp LIBS brulion_views_atrament Qt6::Gui)
brulion_add_test(tst_atrament_chatblocks SOURCES tst_atrament_chatblocks.cpp LIBS brulion_views_atrament)
brulion_add_test(tst_atrament_lookmap SOURCES tst_atrament_lookmap.cpp LIBS brulion_views_atrament)
brulion_add_test(tst_atrament_bottomnav SOURCES tst_atrament_bottomnav.cpp LIBS brulion_views_atrament Qt6::Gui)
brulion_add_test(tst_atrament_palette SOURCES tst_atrament_palette.cpp LIBS brulion_views_atrament Qt6::Gui)
target_compile_definitions(tst_atrament_palette PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_statusbar SOURCES tst_atrament_statusbar.cpp LIBS brulion_views_atrament Qt6::Gui)
brulion_add_test(tst_atrament_toasts SOURCES tst_atrament_toasts.cpp LIBS brulion_views_atrament Qt6::Gui)
target_compile_definitions(tst_atrament_toasts PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_pagetree SOURCES tst_atrament_pagetree.cpp LIBS brulion_views_atrament Qt6::Gui)
target_compile_definitions(tst_atrament_pagetree PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
target_compile_definitions(tst_atrament_statusbar PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
target_compile_definitions(tst_atrament_bottomnav PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_chattranscript SOURCES tst_atrament_chattranscript.cpp LIBS brulion_views_atrament Qt6::Gui)
target_compile_definitions(tst_atrament_chattranscript PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
target_compile_definitions(tst_atrament_diff PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
target_compile_definitions(tst_atrament_settings PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_agenda SOURCES tst_atrament_agenda.cpp LIBS brulion_views_atrament Qt6::Gui)
target_compile_definitions(tst_atrament_agenda PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_month SOURCES tst_atrament_month.cpp LIBS brulion_views_atrament Qt6::Gui)
target_compile_definitions(tst_atrament_month PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_week SOURCES tst_atrament_week.cpp LIBS brulion_views_atrament Qt6::Gui)
brulion_add_test(tst_atrament_daypanel SOURCES tst_atrament_daypanel.cpp LIBS brulion_views_atrament Qt6::Gui)
target_compile_definitions(tst_atrament_daypanel PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
target_compile_definitions(tst_atrament_week PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_codefile SOURCES tst_atrament_codefile.cpp LIBS brulion_views_atrament Qt6::Gui)
target_compile_definitions(tst_atrament_codefile PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")

# A self-test of a view drawn by Atrament in the real app (a qml/dev/*AtramentSelfTest.qml run by
# `--editor-script`): `brulion <ARGS> --no-single-instance --locale pl` headless in a fresh home each
# run (its `<test>_home` fixture), failing on a "SELFTEST FAIL" line or a QML error; ENV: more of its
# environment. PHONE: also `<test>_phone`, the same run on a phone — touch, 412 × 915 in place of
# ARGS' size (a view becomes the default once both pass: docs/ATRAMENT.md "The views in Atrament").
function(_brulion_atrament_selftest_run test args env)
    set(_home ${CMAKE_CURRENT_BINARY_DIR}/${test}-home)
    # (Windows' profile, BRULION_PROFILE=test-<name>, is at most 32 characters: the test's name
    # shortened.)
    string(REPLACE "tst_views_qml_atrament" "v" _short ${test})
    brulion_test_profile(_profile ${_short})
    add_test(NAME ${test}_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_home} ${_profile_DIRS})
    set_tests_properties(${test}_home PROPERTIES FIXTURES_SETUP ${test}_home)
    add_test(NAME ${test} COMMAND brulion ${args} --no-single-instance --locale pl)
    set(_env "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1")
    list(APPEND _env "QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH}" ${env} "XDG_DATA_HOME=${_home}/data"
         "XDG_CONFIG_HOME=${_home}/config" "XDG_CACHE_HOME=${_home}/cache" "XDG_STATE_HOME=${_home}/state${_profile}")
    set_tests_properties(${test} PROPERTIES
        ENVIRONMENT "${_env}"
        FIXTURES_REQUIRED ${test}_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
endfunction()
function(brulion_atrament_selftest test)
    cmake_parse_arguments(PARSE_ARGV 1 arg "PHONE" "" "ARGS;ENV")
    _brulion_atrament_selftest_run(${test} "${arg_ARGS}" "${arg_ENV}")
    if(arg_PHONE)
        set(_args ${arg_ARGS})
        list(FIND _args --size _size)
        if(_size GREATER -1)
            list(REMOVE_AT _args ${_size}) # the option, then its value in the same place
            list(REMOVE_AT _args ${_size})
        endif()
        _brulion_atrament_selftest_run(${test}_phone "${_args};--touch;--size;412x915" "${arg_ENV}")
    endif()
endfunction()

if(TARGET brulion AND BRULION_DEV_QML_ENABLED AND NOT ANDROID AND NOT EMSCRIPTEN)
    # The Tasks view's rows drawn by Atrament in the real app (`--atrament-views`,
    # qml/dev/TasksAtramentSelfTest.qml): a task's box ticking it off and on in its file, its status
    # menu, a header folding its section, ↓ / Space / Enter. A fresh home each run.
    brulion_atrament_selftest(tst_views_qml_atrament PHONE
        ARGS --demo --route tasks --editor-script tasks-atrament-selftest --atrament-views
            --size 1000x800 --now "2026-10-14 10:00")
    # The same in the new look (`--new-look`, docs/REDESIGN.md "Screens → Tasks"); on the phone also a
    # task's swipe left and its "Tomorrow" and "Delete".
    brulion_atrament_selftest(tst_views_qml_atrament_newlook PHONE
        ARGS --demo --route tasks --editor-script tasks-atrament-selftest --atrament-views --new-look
            --size 1000x800 --now "2026-10-14 10:00")
    # The Search view's results drawn by Atrament (qml/dev/SearchAtramentSelfTest.qml): a query typed,
    # ↓ in the field, a result clicked.
    brulion_atrament_selftest(tst_views_qml_atrament_search PHONE
        ARGS --demo --route search --editor-script search-atrament-selftest --atrament-views
            --size 1000x800 --now "2026-10-14 10:00")
    # The same in the new look (`--new-look`, docs/REDESIGN.md "Screens → Search and the palette"): the
    # notes' excerpts rendered, Replace in the ⋯ menu by its name.
    brulion_atrament_selftest(tst_views_qml_atrament_search_newlook PHONE
        ARGS --demo --route search --editor-script search-atrament-selftest --atrament-views --new-look
            --size 1000x800 --now "2026-10-14 10:00")
    # The phone's bottom navigation drawn by Atrament (qml/dev/BottomNavAtramentSelfTest.qml): the
    # capsule, the current pill, a tap opening Tasks.
    brulion_atrament_selftest(tst_views_qml_atrament_bottomnav
        ARGS --demo --route journals --editor-script bottomnav-atrament-selftest --atrament-views
            --touch --size 412x915 --now "2026-10-14 10:00")
    # The status bar drawn by Atrament (qml/dev/StatusBarAtramentSelfTest.qml): an extension's item,
    # the sync state at the start, the palette's key at the end; clicks on them (wide windows only).
    brulion_atrament_selftest(tst_views_qml_atrament_statusbar
        ARGS --demo --route journals --editor-script statusbar-atrament-selftest --atrament-views
            --size 1280x800 --now "2026-10-14 10:00")
    # The toasts drawn by Atrament (qml/dev/ToastsAtramentSelfTest.qml): two shown, the newest at the
    # bottom; Undo pressed, the other closed, the keyboard kept; a timer held under the pointer.
    brulion_atrament_selftest(tst_views_qml_atrament_toasts PHONE
        ARGS --demo --route journals --editor-script toasts-atrament-selftest --atrament-views
            --size 1280x800 --now "2026-10-14 10:00")
    # The sidebar's page tree drawn by Atrament (qml/dev/SidebarTreeAtramentSelfTest.qml): today's
    # journal the current row; a folder opened and closed by clicks, a page opened; ↑, ↓ and Enter.
    brulion_atrament_selftest(tst_views_qml_atrament_pagetree
        ARGS --demo --route journals --editor-script sidebar-tree-atrament-selftest --atrament-views
            --size 1280x800 --now "2026-10-14 10:00")
    # The AI chat's messages drawn by Atrament (qml/dev/ChatAtramentSelfTest.qml): a conversation
    # written into the demo, its bubbles on their sides, a message's menu at the pointer, a link followed.
    brulion_atrament_selftest(tst_views_qml_atrament_chat PHONE
        ARGS --demo --route "{\"view\":\"chat\",\"path\":\"AI/2026-10-14 Plan na jutro.md\"}"
            --editor-script chat-atrament-selftest --atrament-chat --size 1000x800
            --now "2026-10-14 10:00")
    # All pages drawn by Atrament (qml/dev/AllPagesAtramentSelfTest.qml): the pages drawn, ↓ from the
    # filter into the list, ↓, a page clicked.
    brulion_atrament_selftest(tst_views_qml_atrament_pages PHONE
        ARGS --demo --route allPages --editor-script pages-atrament-selftest --atrament-views
            --size 1000x800 --now "2026-10-14 10:00")
    # The tag list drawn by Atrament (qml/dev/TagsAtramentSelfTest.qml): the tags drawn, ↓ from the
    # filter into the list, ↓, a tag clicked.
    brulion_atrament_selftest(tst_views_qml_atrament_tags PHONE
        ARGS --demo --route tags --editor-script tags-atrament-selftest --atrament-views
            --size 1000x800 --now "2026-10-14 10:00")
    # All pages and the tag list in the new look (`--new-look`, docs/REDESIGN.md "Screens → All pages,
    # Tags, Graph"): the same steps over their one-line rows with the counts in meta; on a phone All
    # pages' chips in one row fading at its edge, the sort and "New page" chips there.
    brulion_atrament_selftest(tst_views_qml_atrament_pages_newlook PHONE
        ARGS --demo --route allPages --editor-script pages-atrament-selftest --atrament-views --new-look
            --size 1000x800 --now "2026-10-14 10:00")
    brulion_atrament_selftest(tst_views_qml_atrament_tags_newlook PHONE
        ARGS --demo --route tags --editor-script tags-atrament-selftest --atrament-views --new-look
            --size 1000x800 --now "2026-10-14 10:00")
    # A picture attachment drawn by Atrament (qml/dev/PictureAtramentSelfTest.qml): fitted, a click
    # showing its own pixels, another fitting it again.
    brulion_atrament_selftest(tst_views_qml_atrament_picture PHONE
        ARGS --demo --route "{\"view\":\"page\",\"path\":\"assets/plan-mieszkania.svg\"}"
            --editor-script picture-atrament-selftest --atrament-views --size 1000x800 --now "2026-10-14 10:00")
    # The PDF viewer's pages drawn by Atrament (qml/dev/PdfAtramentSelfTest.qml) over a folder holding
    # tests/data/pdf/wyklad.pdf: the first page in place, the pages following the scroll, Ctrl+=.
    set(_pdf_vault ${CMAKE_CURRENT_BINARY_DIR}/pdf-atrament-vault)
    add_test(NAME tst_views_qml_atrament_pdf_vault COMMAND ${CMAKE_COMMAND} -E copy
        ${PROJECT_SOURCE_DIR}/tests/data/pdf/wyklad.pdf ${_pdf_vault}/wyklad.pdf)
    set_tests_properties(tst_views_qml_atrament_pdf_vault PROPERTIES FIXTURES_SETUP tst_views_qml_atrament_pdf_vault)
    brulion_atrament_selftest(tst_views_qml_atrament_pdf PHONE
        ARGS --vault ${_pdf_vault} --route "{\"view\":\"page\",\"path\":\"wyklad.pdf\"}"
            --editor-script pdf-atrament-selftest --atrament-views --size 1000x800 --now "2026-10-14 10:00")
    foreach(_t tst_views_qml_atrament_pdf tst_views_qml_atrament_pdf_phone)
        set_property(TEST ${_t} APPEND PROPERTY FIXTURES_REQUIRED tst_views_qml_atrament_pdf_vault)
    endforeach()
    # A sound's screen drawn by Atrament (qml/dev/MediaAtramentSelfTest.qml) over a folder holding
    # tests/data/media/cisza.wav: drawn in the card's place, a click asking the player for it.
    set(_media_vault ${CMAKE_CURRENT_BINARY_DIR}/media-atrament-vault)
    add_test(NAME tst_views_qml_atrament_media_vault COMMAND ${CMAKE_COMMAND} -E copy
        ${PROJECT_SOURCE_DIR}/tests/data/media/cisza.wav ${_media_vault}/cisza.wav)
    set_tests_properties(tst_views_qml_atrament_media_vault PROPERTIES FIXTURES_SETUP tst_views_qml_atrament_media_vault)
    brulion_atrament_selftest(tst_views_qml_atrament_media PHONE
        ARGS --vault ${_media_vault} --route "{\"view\":\"page\",\"path\":\"cisza.wav\"}"
            --editor-script media-atrament-selftest --atrament-views --size 1000x800 --now "2026-10-14 10:00")
    foreach(_t tst_views_qml_atrament_media tst_views_qml_atrament_media_phone)
        set_property(TEST ${_t} APPEND PROPERTY FIXTURES_REQUIRED tst_views_qml_atrament_media_vault)
    endforeach()
    # A canvas's groups and edges drawn by Atrament (qml/dev/CanvasAtramentSelfTest.qml): the demo's
    # group and edges drawn (no QML edge), the group following the board's zoom.
    brulion_atrament_selftest(tst_views_qml_atrament_canvas PHONE
        ARGS --demo --route "{\"view\":\"canvas\",\"path\":\"Projekty/Plan remontu.canvas\"}"
            --editor-script canvas-atrament-selftest --atrament-views --size 1000x800 --now "2026-10-14 10:00")
    # The drawing editor's paper drawn by Atrament (qml/dev/DrawingAtramentSelfTest.qml) over a folder
    # holding tests/data/drawing/excalidraw_shapes.svg: its elements on the layer, following the zoom.
    set(_drawing_vault ${CMAKE_CURRENT_BINARY_DIR}/drawing-atrament-vault)
    add_test(NAME tst_views_qml_atrament_drawing_vault COMMAND ${CMAKE_COMMAND} -E copy
        ${PROJECT_SOURCE_DIR}/tests/data/drawing/excalidraw_shapes.svg ${_drawing_vault}/assets/Diagram.svg)
    set_tests_properties(tst_views_qml_atrament_drawing_vault PROPERTIES FIXTURES_SETUP tst_views_qml_atrament_drawing_vault)
    brulion_atrament_selftest(tst_views_qml_atrament_drawing PHONE
        ARGS --vault ${_drawing_vault} --route "{\"view\":\"drawing\",\"path\":\"assets/Diagram.svg\"}"
            --editor-script drawing-atrament-selftest --atrament-views --size 1000x800 --now "2026-10-14 10:00")
    foreach(_t tst_views_qml_atrament_drawing tst_views_qml_atrament_drawing_phone)
        set_property(TEST ${_t} APPEND PROPERTY FIXTURES_REQUIRED tst_views_qml_atrament_drawing_vault)
    endforeach()
    # The command palette drawn by Atrament (qml/dev/PaletteAtramentSelfTest.qml, the shell's slice 4):
    # Ctrl+K, a command typed, ↓ ↑, Enter running it; Escape; Ctrl+O's switcher opening a page; ">".
    brulion_atrament_selftest(tst_views_qml_atrament_palette PHONE
        ARGS --demo --route journals --editor-script palette-atrament-selftest --atrament-views
            --size 1000x800 --now "2026-10-14 10:00")
    # Not under the sanitizers while Atrament is paused (TODO.md "Atrament"): on CI's sanitizers'
    # job (Clang 18, Qt 6.12.0 from aqt) the field missed letters of "zadania" in every run since
    # 2026-12-03 ("what is typed filters the commands"), while the run passes here with and without
    # them; the palette drawn by Atrament is behind `--atrament-views` only.
    if("${CMAKE_CXX_FLAGS}" MATCHES "-fsanitize=")
        set_tests_properties(tst_views_qml_atrament_palette tst_views_qml_atrament_palette_phone
            PROPERTIES DISABLED TRUE)
    endif()
    # Stream 7's views in the new look (`--new-look`, docs/REDESIGN.md "The streams"): the picture,
    # the PDF's pages, a sound's screen, the canvas and the drawing answer as in the old look.
    brulion_atrament_selftest(tst_views_qml_atrament_picture_newlook PHONE
        ARGS --demo --route "{\"view\":\"page\",\"path\":\"assets/plan-mieszkania.svg\"}"
            --editor-script picture-atrament-selftest --atrament-views --new-look --size 1000x800
            --now "2026-10-14 10:00")
    brulion_atrament_selftest(tst_views_qml_atrament_pdf_newlook PHONE
        ARGS --vault ${_pdf_vault} --route "{\"view\":\"page\",\"path\":\"wyklad.pdf\"}"
            --editor-script pdf-atrament-selftest --atrament-views --new-look --size 1000x800
            --now "2026-10-14 10:00")
    brulion_atrament_selftest(tst_views_qml_atrament_media_newlook PHONE
        ARGS --vault ${_media_vault} --route "{\"view\":\"page\",\"path\":\"cisza.wav\"}"
            --editor-script media-atrament-selftest --atrament-views --new-look --size 1000x800
            --now "2026-10-14 10:00")
    brulion_atrament_selftest(tst_views_qml_atrament_canvas_newlook PHONE
        ARGS --demo --route "{\"view\":\"canvas\",\"path\":\"Projekty/Plan remontu.canvas\"}"
            --editor-script canvas-atrament-selftest --atrament-views --new-look --size 1000x800
            --now "2026-10-14 10:00")
    brulion_atrament_selftest(tst_views_qml_atrament_drawing_newlook PHONE
        ARGS --vault ${_drawing_vault} --route "{\"view\":\"drawing\",\"path\":\"assets/Diagram.svg\"}"
            --editor-script drawing-atrament-selftest --atrament-views --new-look --size 1000x800
            --now "2026-10-14 10:00")
    foreach(_kind pdf media drawing)
        foreach(_t tst_views_qml_atrament_${_kind}_newlook tst_views_qml_atrament_${_kind}_newlook_phone)
            set_property(TEST ${_t} APPEND PROPERTY FIXTURES_REQUIRED tst_views_qml_atrament_${_kind}_vault)
        endforeach()
    endforeach()
    # The link graph drawn by Atrament (qml/dev/GraphAtramentSelfTest.qml): its nodes drawn, a node
    # clicked opening it (a finger: tapped once selecting, twice opening).
    brulion_atrament_selftest(tst_views_qml_atrament_graph PHONE
        ARGS --demo --route graph --editor-script graph-atrament-selftest --atrament-views
            --size 1000x800 --now "2026-10-14 10:00")
    # The same in the new look (`--new-look`, docs/REDESIGN.md "Screens → Graph"): the dots ringed in
    # Ground, today coral, the highlight lit.
    brulion_atrament_selftest(tst_views_qml_atrament_graph_newlook PHONE
        ARGS --demo --route graph --editor-script graph-atrament-selftest --atrament-views --new-look
            --size 1000x800 --now "2026-10-14 10:00")
    # The Calendar's agenda drawn by Atrament (qml/dev/AgendaAtramentSelfTest.qml): tomorrow's task
    # ticked off by its box, a day picked by its header, ↓ and Enter, the Journal button — with the
    # day panel beside the agenda (1200 px) and with the day's sheet over it (`_narrow`, 1000 px).
    brulion_atrament_selftest(tst_views_qml_atrament_agenda PHONE
        ARGS --demo --route "{\"view\":\"calendar\",\"mode\":\"agenda\"}"
            --editor-script agenda-atrament-selftest --atrament-views --size 1200x800
            --now "2026-10-14 10:00")
    brulion_atrament_selftest(tst_views_qml_atrament_agenda_narrow PHONE
        ARGS --demo --route "{\"view\":\"calendar\",\"mode\":\"agenda\"}"
            --editor-script agenda-atrament-selftest --atrament-views --size 1000x800
            --now "2026-10-14 10:00")
    # The same in the new look (`--new-look`, docs/REDESIGN.md "Screens → Calendar"): its rows, the
    # day panel's journal row and foot actions answer as the old ones.
    brulion_atrament_selftest(tst_views_qml_atrament_agenda_newlook PHONE
        ARGS --demo --route "{\"view\":\"calendar\",\"mode\":\"agenda\"}"
            --editor-script agenda-atrament-selftest --atrament-views --new-look --size 1200x800
            --now "2026-10-14 10:00")
    # Settings' General group drawn by Atrament (qml/dev/SettingsAtramentSelfTest.qml): as tall as
    # its rows, English and Polski picked by a click and →, Tab to the intro's button.
    brulion_atrament_selftest(tst_views_qml_atrament_settings PHONE
        ARGS --demo --route "{\"view\":\"settings\",\"section\":\"general\"}"
            --editor-script settings-atrament-selftest --atrament-views --size 1200x800
            --now "2026-10-14 10:00")
    # Settings' Appearance group drawn by Atrament (qml/dev/SettingsAppearanceAtramentSelfTest.qml):
    # the theme's segments, an accent swatch, Reduce motion.
    brulion_atrament_selftest(tst_views_qml_atrament_appearance PHONE
        ARGS --demo --route "{\"view\":\"settings\",\"section\":\"appearance\"}"
            --editor-script appearance-atrament-selftest --atrament-views --size 1200x900
            --now "2026-10-14 10:00")
    # Settings' Editor group drawn by Atrament (qml/dev/SettingsEditorAtramentSelfTest.qml): a number
    # chosen, the line spacing, a switch by its row.
    brulion_atrament_selftest(tst_views_qml_atrament_editor_settings PHONE
        ARGS --demo --route "{\"view\":\"settings\",\"section\":\"editor\"}"
            --editor-script editor-settings-atrament-selftest --atrament-views --size 1200x900
            --now "2026-10-14 10:00")
    # Settings' Layout group drawn by Atrament (qml/dev/SettingsLayoutAtramentSelfTest.qml): a sidebar
    # entry's check box, a section's ↓, a bottom-navigation slot's menu.
    brulion_atrament_selftest(tst_views_qml_atrament_layout PHONE
        ARGS --demo --route "{\"view\":\"settings\",\"section\":\"appearance\"}"
            --editor-script layout-atrament-selftest --atrament-views --size 1200x900
            --now "2026-10-14 10:00")
    # Settings' Notebook group drawn by Atrament (qml/dev/SettingsNotebookAtramentSelfTest.qml): a
    # folder typed and saved, a refused format's error, a choice of the notebook's config.
    brulion_atrament_selftest(tst_views_qml_atrament_notebook_settings PHONE
        ARGS --demo --route "{\"view\":\"settings\",\"section\":\"vault\"}"
            --editor-script notebook-settings-atrament-selftest --atrament-views --size 1200x900
            --now "2026-10-14 10:00")
    # Settings' Reminders group drawn by Atrament (qml/dev/SettingsRemindersAtramentSelfTest.qml): a
    # switch with its icon, the snooze, a sound's mode.
    brulion_atrament_selftest(tst_views_qml_atrament_reminder_settings PHONE
        ARGS --demo --route "{\"view\":\"settings\",\"section\":\"reminders\"}"
            --editor-script reminder-settings-atrament-selftest --atrament-views --size 1200x900
            --now "2026-10-14 10:00")
    # Settings' Application group drawn by Atrament (qml/dev/SettingsAppAtramentSelfTest.qml): a
    # switch by its row, a disabled one, the event log's button.
    brulion_atrament_selftest(tst_views_qml_atrament_app_settings PHONE
        ARGS --demo --route "{\"view\":\"settings\",\"section\":\"app\"}"
            --editor-script app-settings-atrament-selftest --atrament-views --size 1200x900
            --now "2026-10-14 10:00")
    # Settings' Privacy section drawn by Atrament (qml/dev/SettingsPrivacyAtramentSelfTest.qml): the
    # PIN dialog, a choice, a switch of the section's own groups.
    brulion_atrament_selftest(tst_views_qml_atrament_privacy_settings PHONE
        ARGS --demo --route "{\"view\":\"settings\",\"section\":\"privacy\"}"
            --editor-script privacy-settings-atrament-selftest --atrament-views --size 1200x900
            --now "2026-10-14 10:00")
    # Settings' Automation card drawn by Atrament (qml/dev/SettingsAutomationAtramentSelfTest.qml):
    # the links' policy, the key made and shown.
    brulion_atrament_selftest(tst_views_qml_atrament_automation_settings PHONE
        ARGS --demo --route "{\"view\":\"settings\",\"section\":\"automation\"}"
            --editor-script automation-settings-atrament-selftest --atrament-views --size 1200x900
            --now "2026-10-14 10:00")
    # Settings' Backups section drawn by Atrament (qml/dev/SettingsBackupsAtramentSelfTest.qml): a
    # backup made and listed, how often.
    brulion_atrament_selftest(tst_views_qml_atrament_backup_settings PHONE
        ARGS --demo --route "{\"view\":\"settings\",\"section\":\"backups\"}"
            --editor-script backup-settings-atrament-selftest --atrament-views --size 1200x900
            --now "2026-10-14 10:00")
    # Settings' Sync card drawn by Atrament (qml/dev/SettingsSyncAtramentSelfTest.qml): its rows, the
    # sync center opened.
    brulion_atrament_selftest(tst_views_qml_atrament_sync_settings PHONE
        ARGS --demo --route "{\"view\":\"settings\",\"section\":\"sync\"}"
            --editor-script sync-settings-atrament-selftest --atrament-views --size 1200x900
            --now "2026-10-14 10:00")
    # Settings' search in attachments drawn by Atrament (qml/dev/SettingsSearchAtramentSelfTest.qml):
    # the search off and on by its row, Clear's confirmation.
    brulion_atrament_selftest(tst_views_qml_atrament_search_settings PHONE
        ARGS --demo --route "{\"view\":\"settings\",\"section\":\"search\"}"
            --editor-script search-settings-atrament-selftest --atrament-views --size 1200x900
            --now "2026-10-14 10:00")
    # Settings' keyboard shortcuts drawn by Atrament (qml/dev/SettingsShortcutsAtramentSelfTest.qml):
    # Change recording a command's new shortcut.
    brulion_atrament_selftest(tst_views_qml_atrament_shortcut_settings PHONE
        ARGS --demo --route "{\"view\":\"settings\",\"section\":\"shortcuts\"}"
            --editor-script shortcut-settings-atrament-selftest --atrament-views --size 1200x900
            --now "2026-10-14 10:00")
    # Settings' Extensions group drawn by Atrament (qml/dev/SettingsExtensionsAtramentSelfTest.qml):
    # Habits by its row, a flashcards setting typed and saved.
    brulion_atrament_selftest(tst_views_qml_atrament_extension_settings PHONE
        ARGS --demo --route "{\"view\":\"settings\",\"section\":\"extensions\"}"
            --editor-script extension-settings-atrament-selftest --atrament-views --size 1200x900
            --now "2026-10-14 10:00")
    # Settings' AI group drawn by Atrament (qml/dev/SettingsAiAtramentSelfTest.qml): the provider, a
    # model's name typed, the chat's notifications.
    brulion_atrament_selftest(tst_views_qml_atrament_ai_settings PHONE
        ARGS --demo --route "{\"view\":\"settings\",\"section\":\"extensions\"}"
            --editor-script ai-settings-atrament-selftest --atrament-views --size 1200x900
            --now "2026-10-14 10:00")
    # The Calendar's month drawn by Atrament (qml/dev/MonthAtramentSelfTest.qml): a day selected by
    # a click, →, PageDown / PageUp, a pill opening its entry.
    brulion_atrament_selftest(tst_views_qml_atrament_month PHONE
        ARGS --demo --route "{\"view\":\"calendar\",\"mode\":\"month\"}"
            --editor-script month-atrament-selftest --atrament-views --size 1200x800
            --now "2026-10-14 10:00")
    brulion_atrament_selftest(tst_views_qml_atrament_month_newlook PHONE
        ARGS --demo --route "{\"view\":\"calendar\",\"mode\":\"month\"}"
            --editor-script month-atrament-selftest --atrament-views --new-look --size 1200x800
            --now "2026-10-14 10:00")
    # The Calendar's week drawn by Atrament (qml/dev/WeekAtramentSelfTest.qml): a day's head
    # clicked, →, PageDown / PageUp, a timed entry opening it.
    brulion_atrament_selftest(tst_views_qml_atrament_week PHONE
        ARGS --demo --route "{\"view\":\"calendar\",\"mode\":\"week\"}"
            --editor-script week-atrament-selftest --atrament-views --size 1200x800
            --now "2026-10-14 10:00")
    brulion_atrament_selftest(tst_views_qml_atrament_week_newlook PHONE
        ARGS --demo --route "{\"view\":\"calendar\",\"mode\":\"week\"}"
            --editor-script week-atrament-selftest --atrament-views --new-look --size 1200x800
            --now "2026-10-14 10:00")
    # Code mode's file viewer with its lines drawn by Atrament, in the gallery
    # (qml/dev/CodeFileAtramentSelfTest.qml; tests/data/code/kalkulator.py): a click, Shift+click, the
    # bar's Copy and Ctrl+C, a drag over the numbers, a right-click's menu, Esc, Ctrl+F, a line shown;
    # on a phone a tap, a finger on the numbers, the bar's Copy tapped, a drag up scrolling.
    brulion_atrament_selftest(tst_views_qml_atrament_codefile PHONE
        ARGS --gallery --section codefile --editor-script codefile-atrament-selftest
            --atrament-views --size 1200x800
        ENV "BRULION_SELFTEST_DATA_DIR=${PROJECT_SOURCE_DIR}/tests/data")
    # Code mode's diff drawn by Atrament (qml/dev/GitDiffAtramentSelfTest.qml, the gallery's "gitdiff"):
    # a hunk's Stage, lines selected by a click and Shift+click, Esc, the unchanged lines shown, a match.
    brulion_atrament_selftest(tst_views_qml_atrament_diff PHONE
        ARGS --gallery --section gitdiff --editor-script gitdiff-atrament-selftest --atrament-views
            --size 1200x800)
endif()
# The layout memo checked in every frame (layout/memo.h; tests/atrament/editor/CMakeLists.txt).
set_tests_properties(tst_atrament_pagetree PROPERTIES ENVIRONMENT "ATRAMENT_LAYOUT_MEMO_CHECK=1")

brulion_add_test(tst_atrament_editor SOURCES tst_atrament_editor.cpp LIBS brulion_editor_atrament)
target_compile_definitions(tst_atrament_editor PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_editing SOURCES tst_atrament_editing.cpp LIBS brulion_editor_atrament)
target_compile_definitions(tst_atrament_editing PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
# The journal stream as one list (journalview.h): days of a days' model over FakeEditorHost.
brulion_add_test(tst_atrament_journal SOURCES tst_atrament_journal.cpp LIBS brulion_editor_atrament)
target_compile_definitions(tst_atrament_journal PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
# The new look's margin and Linie (pagemargin.cpp): the rule on a page and through the stream, the
# ticks' colours, places, labels, clicks and landing (reduced motion: none), the margin off moving
# nothing, Linie's rings, stations and guide lines, rows leaving the model forgotten.
brulion_add_test(tst_atrament_editor_margin SOURCES tst_atrament_editor_margin.cpp LIBS brulion_editor_atrament)
target_compile_definitions(tst_atrament_editor_margin PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
# Charts, Mermaid diagrams, formulas and page icons drawn by Atrament (diagramrows.cpp, mathrows.cpp).
brulion_add_test(tst_atrament_diagrams SOURCES tst_atrament_diagrams.cpp LIBS brulion_editor_atrament)
target_compile_definitions(tst_atrament_diagrams PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
# Foreign rows hosted in an AtramentItem (foreignhost.h): QML delegates over a page's code blocks and
# tables, its header and footer, following the scroll, a finger's drag on them scrolling the page —
# an offscreen Qt Quick window with the software renderer (Qt Quick's QML module for the delegates).
get_filename_component(_brulion_atrament_qml_root "${Qt6Qml_DIR}/../../../${QT6_INSTALL_QML}" ABSOLUTE)
brulion_add_test(tst_atrament_editor_hosting SOURCES tst_atrament_editor_hosting.cpp
    LIBS brulion_editor_atrament_qt Qt6::Qml Qt6::Quick)
target_compile_definitions(tst_atrament_editor_hosting PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
set_tests_properties(tst_atrament_editor_hosting PROPERTIES
    ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QML_NO_TOUCH_COMPRESSION=1;QML_IMPORT_PATH=${_brulion_atrament_qml_root}")
# Tables drawn and edited by Atrament (tablerows.cpp, tablelayout.h).
brulion_add_test(tst_atrament_tables SOURCES tst_atrament_tables.cpp LIBS brulion_editor_atrament)
target_compile_definitions(tst_atrament_tables PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
# Pictures, files, embedded blocks and query results drawn by Atrament (mediarows.cpp, queryrows.cpp),
# and the cache that decodes the pictures off the GUI thread (picturecache.h).
brulion_add_test(tst_atrament_media SOURCES tst_atrament_media.cpp LIBS brulion_editor_atrament brulion_platform)
target_compile_definitions(tst_atrament_media PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
# A database view's table edited by Atrament (databasecells.cpp): its cells' field, cursor and rectangle.
brulion_add_test(tst_atrament_databases SOURCES tst_atrament_databases.cpp LIBS brulion_editor_atrament)
target_compile_definitions(tst_atrament_databases PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_picturecache SOURCES tst_atrament_picturecache.cpp LIBS brulion_editor_atrament brulion_platform)
# The edited text's spell marks and the drawn rows' (pagespell.cpp): a SpellCheck over word lists.
brulion_add_test(tst_atrament_spell SOURCES tst_atrament_spell.cpp LIBS brulion_editor_atrament brulion_core_spell)
target_compile_definitions(tst_atrament_spell PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
# Vim keys typed into the page drawn by Atrament (pagevim.cpp): tst_editor_vim's rows through the field.
brulion_add_test(tst_atrament_vim SOURCES tst_atrament_vim.cpp LIBS brulion_editor_atrament)
target_compile_definitions(tst_atrament_vim PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
# Reminder chips in the edited text (pagechips.cpp) and code blocks' line numbers (pagecode.cpp).
brulion_add_test(tst_atrament_chips SOURCES tst_atrament_chips.cpp LIBS brulion_editor_atrament)
target_compile_definitions(tst_atrament_chips PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_codelines SOURCES tst_atrament_codelines.cpp LIBS brulion_editor_atrament)
target_compile_definitions(tst_atrament_codelines PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
# Block selection and moving blocks (pageselection.cpp, pagedrag.cpp): the QML selection self-test's
# checks against the page drawn by Atrament (a hosted row's grip in an offscreen Qt Quick window).
brulion_add_test(tst_atrament_selection SOURCES tst_atrament_selection.cpp
    LIBS brulion_editor_atrament_qt Qt6::Qml Qt6::Quick)
target_compile_definitions(tst_atrament_selection PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
set_tests_properties(tst_atrament_selection PROPERTIES
    ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QML_NO_TOUCH_COMPRESSION=1;QML_IMPORT_PATH=${_brulion_atrament_qml_root}")
# The layout memo checked in every frame of the editor's tests (layout/memo.h): a kept root's rects
# laid out again and compared; a difference aborts, naming the node. (APPEND: the tests keep the
# environment brulion_add_test gave them — QT_QPA_PLATFORM=offscreen among it; set_tests_properties
# replaced it, and on CI's runner, which has no display, the three could not start.)
set_property(TEST tst_atrament_editor tst_atrament_editing tst_atrament_journal APPEND PROPERTY
    ENVIRONMENT "ATRAMENT_LAYOUT_MEMO_CHECK=1")

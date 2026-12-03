# Block editor (src/app/editor, library brulion_editor): pure helpers, BlockListModel +
# PageController behaviour, suggestions, the Markdown highlighter. Run offscreen (QGuiApplication).
brulion_add_test(tst_editor_blocktext
    SOURCES tst_editor_blocktext.cpp
    LIBS brulion_editor brulion_core_markdown brulion_core_calc brulion_core_text)
# The editor's history (undostack.h): QUndoStack's behaviour in QtCore (docs/ATRAMENT.md, E5).
brulion_add_test(tst_editor_undostack SOURCES tst_editor_undostack.cpp LIBS brulion_editor_model)
# (brulion_core_notebook: the links `brulion-cli block link` gives, compared with the copied ones.)
# (brulion_platform: the browser pick's files, pickedfiles.h, for PageController::pictureReceiver.)
brulion_add_test(tst_editor_controller
    SOURCES tst_editor_controller.cpp
    LIBS brulion_editor brulion_core_markdown brulion_core_calc brulion_core_text brulion_core_notebook
         brulion_core_drawing brulion_platform)
# (The app's Polish translation, where it is built, for the drawings' file names.)
target_compile_definitions(tst_editor_controller PRIVATE BRULION_APP_QM_DIR="${CMAKE_BINARY_DIR}/src/app")
# Its 3000- and 5000-block cases take minutes under the sanitizers on CI runners (279 s of
# ctest's default 300 s before 0.2.0, then over it): scale the limit like the tests' own ones.
# (QtTest's own per-function limit scales in brulion_add_test: the 3000-block undo case alone
# once ran past its default 300 s.)
math(EXPR _controller_timeout "300 + 30 * ${BRULION_TEST_SLOWDOWN}")
set_tests_properties(tst_editor_controller PROPERTIES TIMEOUT ${_controller_timeout})
# Typing costs the block: the model's typing fast path against its full refresh (scripted and
# random edits compared after every step, every change of a role told), the dirty check while a
# block is typed in.
brulion_add_test(tst_editor_typing
    SOURCES tst_editor_typing.cpp
    LIBS brulion_editor brulion_core_markdown brulion_core_calc brulion_core_text)
# Calculations across edits: definitions above, sum(above), calc fences, frontmatter, and random
# edits checked against a model computing everything from scratch (BlockListModel keeps results
# across calc-neutral edits).
brulion_add_test(tst_editor_calc
    SOURCES tst_editor_calc.cpp
    LIBS brulion_editor brulion_core_markdown brulion_core_calc brulion_core_text)
# The block selection: ranges, Shift+arrows, copy / cut / paste with the real clipboard (the HTML
# flavour rendered only when asked for: LazyHtmlMimeData), range operations and their undo steps,
# ids on paste, HTML from other apps.
brulion_add_test(tst_editor_selection
    SOURCES tst_editor_selection.cpp
    LIBS brulion_editor brulion_core_markdown)
# Moving blocks to another place of their page (blockmove.h: drag to move's drop between any two
# rows, deeper or shallower): the plan of range steps applied as content in → content out, what it
# refuses.
brulion_add_test(tst_editor_blockmove
    SOURCES tst_editor_blockmove.cpp
    LIBS brulion_editor brulion_core_markdown)
# A selection over several days of the journal stream (StreamSelection): each day's part, keys,
# taps, drags across the days' edges, days destroyed and created again, the copy with day links.
brulion_add_test(tst_editor_streamselection
    SOURCES tst_editor_streamselection.cpp
    LIBS brulion_editor brulion_core_markdown)
# The find bar over the journal stream's days (StreamFind): counts, moving between days, replacing.
brulion_add_test(tst_editor_streamfind
    SOURCES tst_editor_streamfind.cpp
    LIBS brulion_editor brulion_core_markdown)
brulion_add_test(tst_editor_suggestions
    SOURCES tst_editor_suggestions.cpp
    LIBS brulion_editor)
brulion_add_test(tst_editor_highlighter
    SOURCES tst_editor_highlighter.cpp
    LIBS brulion_editor)
# The highlighter's rules as a pure function (markdownstyles.h): every construct in each mode, source
# mode's states across lines, the prose for spell checking, the reminder chips, the flattened runs and,
# character by character over a corpus, the same look as MarkdownHighlighter's formats.
brulion_add_test(tst_editor_markdownstyles
    SOURCES tst_editor_markdownstyles.cpp
    LIBS brulion_editor)
# Source mode's TextEdit handing its edits to PageController one at a time (SourceTextSync): random
# edits, undo / redo and formats over every kind of line ending, the fallbacks, the safety net and a
# keystroke's cost on a 500 KB page against handing over the whole text.
# Vim keys (VimSession): the engine of the core module vim over a page's blocks (VimPageBuffer) and
# over source mode's TextEdit (VimSourceBuffer) — lines and blocks, one undo step per change,
# visual selections, registers across pages, a key's cost on a 5000-block page.
brulion_add_test(tst_editor_vim
    SOURCES tst_editor_vim.cpp
    LIBS brulion_editor brulion_core_vim Qt6::Qml Qt6::Quick)
brulion_add_test(tst_editor_sourcesync
    SOURCES tst_editor_sourcesync.cpp
    LIBS brulion_editor)
# Input rules in source mode (SourceInputRules): typing replaced on the caret's line, one undo step of
# its own, never on a paste, an edit of code, in code, math, a comment, a URL or the frontmatter.
brulion_add_test(tst_editor_sourceinputrules
    SOURCES tst_editor_sourceinputrules.cpp
    LIBS brulion_editor Qt6::Qml Qt6::Quick)
# Spell checking (SpellCheck on its worker thread over word-list backends; MarkdownHighlighter's
# underlines): verdicts pending then in, batches, the cache, languages from the setting and the UI
# language, the personal dictionary and ignored words (no flicker: wrong words stay marked until
# asked again), suggestions, a slow backend never blocking the UI thread; the underlines only on
# prose — not on code, links, tags, dates, fences —, the word at the caret, misspelledAt().
brulion_add_test(tst_editor_spellcheck
    SOURCES tst_editor_spellcheck.cpp
    LIBS brulion_editor brulion_core_spell)
# The rounded shapes of the rendered text's chips, tags, code and highlights (RichTextPills) on
# InlineRenderer's real HTML: brushes taken off, kinds, rectangles per line, the fixed line height;
# the text set by it and cut after a number of lines with "…" (the lists' BRichText).
brulion_add_test(tst_editor_richpills
    SOURCES tst_editor_richpills.cpp
    LIBS brulion_editor brulion_core_markdown)
# The links of a rendered text as accessible items (RichTextLinks): one per anchor — each path part
# of [[A/B/C]] too —, their rectangles from the TextEdit's document or the Text's HTML laid out again.
brulion_add_test(tst_editor_richlinks
    SOURCES tst_editor_richlinks.cpp
    LIBS brulion_editor brulion_core_markdown)
# What a link's hover preview shows (LinkPreview): pages, sections, blocks, missing ones, links
# without a preview, escaping, the routes followed from it.
brulion_add_test(tst_editor_linkpreview
    SOURCES tst_editor_linkpreview.cpp
    LIBS brulion_editor)
brulion_add_test(tst_editor_queryresults
    SOURCES tst_editor_queryresults.cpp
    LIBS brulion_editor)
brulion_add_test(tst_editor_notemode
    SOURCES tst_editor_notemode.cpp
    LIBS brulion_editor brulion_core_markdown)
# Reading mode: PageController.readOnly refuses every edit, reading (selecting, copying, folding,
# links, changes from outside) goes on.
brulion_add_test(tst_editor_readonly
    SOURCES tst_editor_readonly.cpp
    LIBS brulion_editor brulion_core_markdown)
# Page properties as typed fields: PageController's edits, suggestions, the properties roles.
brulion_add_test(tst_editor_pageprops
    SOURCES tst_editor_pageprops.cpp
    LIBS brulion_editor brulion_core_markdown Qt6::Qml)
# The page's look (icon, cover) and coloured highlights: PageController.look, its edits, setHighlight.
brulion_add_test(tst_editor_look
    SOURCES tst_editor_look.cpp
    LIBS brulion_editor brulion_core_markdown)
# The note's own options (line numbers, picture frames, text width, tasks): PageController.noteOptions,
# setNoteOption.
brulion_add_test(tst_editor_noteoptions
    SOURCES tst_editor_noteoptions.cpp
    LIBS brulion_editor brulion_core_markdown)
# The size of embedded pictures read from their headers / an SVG's root (picturesize.h).
# The block views' helpers (blockviews.h): the roles shaped for compiled QML, ChipFlow's places,
# KeyListModel's kept rows.
brulion_add_test(tst_editor_blockviews
    SOURCES tst_editor_blockviews.cpp
    LIBS brulion_editor Qt6::Quick)
brulion_add_test(tst_editor_picturesize
    SOURCES tst_editor_picturesize.cpp
    LIBS brulion_editorhost brulion_core_drawing brulion_platform Qt6::Gui)
# The image plugins a picture's checks load: the format's own, not all of them.
brulion_add_test(tst_editor_imageplugins
    SOURCES tst_editor_imageplugins.cpp
    LIBS brulion_editorhost brulion_platform Qt6::Gui)

# The block editor in its real QML (the playground, `brulion --editor --editor-script selftest`):
# keyboard flows (Enter, Backspace, Tab, Up/Down, Alt+Up/Down, Ctrl+Z, Ctrl+Enter, Esc,
# completions, folding, source mode, paste) through the actual delegates, with real key and
# input-method events (EditorInput: preedit compositions, no-break spaces, typing into a block
# scrolled out of view, table cells, a dialog while the page changes); exit code = failures.
# The uninstalled app finds Qt's QML modules (QtQuick.Controls…) through QML_IMPORT_PATH: Qt's
# QML directory next to the Qt6Qml package (in Nix builds QtQml lives in its own prefix, which
# an unwrapped binary does not know). Skipped when that directory cannot be found, and without
# the developer QML (BRULION_DEV_QML, src/app/CMakeLists.txt), which has the playground.
get_filename_component(_brulion_qt_qml_root "${Qt6Qml_DIR}/../../../${QT6_INSTALL_QML}" ABSOLUTE)
# tst_editor_suggestions' ListView test imports QtQuick: give it Qt's QML directory, as below, so
# that it does not depend on the caller's environment (it skips when QtQuick cannot be imported).
if(EXISTS "${_brulion_qt_qml_root}/QtQuick")
    set_tests_properties(tst_editor_suggestions PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH}")
endif()
if(TARGET brulion AND BRULION_DEV_QML_ENABLED AND EXISTS "${_brulion_qt_qml_root}/QtQuick/Controls")
    # The playground's waits for something asynchronous last BRULION_TEST_SLOWDOWN times longer
    # (DevTools.testSlowdown; 25 in sanitizer builds), and so may a run whose waits fail.
    set(_playground_env "BRULION_TEST_SLOWDOWN=${BRULION_TEST_SLOWDOWN};QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH}")
    math(EXPR _playground_timeout "90 + 10 * ${BRULION_TEST_SLOWDOWN}")
    math(EXPR _playground_timeout_long "120 + 10 * ${BRULION_TEST_SLOWDOWN}")
    add_test(NAME tst_editor_qml
        COMMAND brulion --editor --editor-script selftest --no-single-instance
            --size 1280x800 --now "2026-10-15 10:00" --locale pl)
    # A TypeError means QML code ran on something already destroyed (deferred work of a gone
    # editor): a failure even when every step passed; so is a binding loop (the touch toolbar's
    # Loader had one).
    set_tests_properties(tst_editor_qml PROPERTIES
        ENVIRONMENT "${_playground_env}"
        TIMEOUT ${_playground_timeout} FAIL_REGULAR_EXPRESSION "TypeError;ReferenceError;Binding loop detected")
    # The round clock (BTimePicker, BTimePickerDialog) and the clock buttons of the reminder's date
    # picker and the calendar's add dialog (`--editor-script clock`), with real mouse or touch input
    # (QtTest's TestEvent): on a desktop, a phone, and a phone held sideways (the dial has to fit).
    if(EXISTS "${_brulion_qt_qml_root}/QtTest")
        foreach(_clock "tst_editor_qml_clock;1280x800;" "tst_editor_qml_clock_phone;412x915;--touch"
                       "tst_editor_qml_clock_landscape;915x412;--touch")
            list(GET _clock 0 _clock_test)
            list(GET _clock 1 _clock_size)
            list(GET _clock 2 _clock_touch)
            add_test(NAME ${_clock_test}
                COMMAND brulion --editor --editor-script clock --no-single-instance
                    --size ${_clock_size} ${_clock_touch} --now "2026-10-15 10:00" --locale pl)
            set_tests_properties(${_clock_test} PROPERTIES
                ENVIRONMENT "${_playground_env}"
                TIMEOUT ${_playground_timeout} FAIL_REGULAR_EXPRESSION "TypeError;ReferenceError;Binding loop detected")
        endforeach()
    endif()
    # The task status menu and commands (`--editor-script taskstatus`): right-clicks with the mouse
    # on a desktop, long presses with a finger on a phone (QtTest's TestEvent), menu keys, the "/"
    # commands typed with real keys, the touch toolbar's task button held down.
    if(EXISTS "${_brulion_qt_qml_root}/QtTest")
        foreach(_status "tst_editor_qml_taskstatus;1280x800;" "tst_editor_qml_taskstatus_touch;412x915;--touch")
            list(GET _status 0 _status_test)
            list(GET _status 1 _status_size)
            list(GET _status 2 _status_touch)
            add_test(NAME ${_status_test}
                COMMAND brulion --editor --editor-script taskstatus --no-single-instance
                    --size ${_status_size} ${_status_touch} --now "2026-10-15 10:00" --locale pl)
            set_tests_properties(${_status_test} PROPERTIES
                ENVIRONMENT "${_playground_env}"
                TIMEOUT ${_playground_timeout} FAIL_REGULAR_EXPRESSION "TypeError;ReferenceError;Binding loop detected;SELFTEST FAIL")
        endforeach()
        # The task menu's timer and dependency picker (`--editor-script taskclock`, docs/SYNTAX.md §5).
        foreach(_clockmenu "tst_editor_qml_taskclock;1280x800;" "tst_editor_qml_taskclock_touch;412x915;--touch")
            list(GET _clockmenu 0 _clockmenu_test)
            list(GET _clockmenu 1 _clockmenu_size)
            list(GET _clockmenu 2 _clockmenu_touch)
            add_test(NAME ${_clockmenu_test}
                COMMAND brulion --editor --editor-script taskclock --no-single-instance
                    --size ${_clockmenu_size} ${_clockmenu_touch} --now "2026-10-15 10:00" --locale pl)
            set_tests_properties(${_clockmenu_test} PROPERTIES
                ENVIRONMENT "${_playground_env}"
                TIMEOUT ${_playground_timeout} FAIL_REGULAR_EXPRESSION "TypeError;ReferenceError;Binding loop detected;SELFTEST FAIL")
        endforeach()
        # The menu of date chips (`--editor-script datechips`): right-clicks with the mouse on a
        # desktop, long presses with a finger on a phone on 📅 and ⏰ chips, its items tapped.
        foreach(_chips "tst_editor_qml_datechips;1280x800;" "tst_editor_qml_datechips_touch;412x915;--touch")
            list(GET _chips 0 _chips_test)
            list(GET _chips 1 _chips_size)
            list(GET _chips 2 _chips_touch)
            add_test(NAME ${_chips_test}
                COMMAND brulion --editor --editor-script datechips --no-single-instance
                    --size ${_chips_size} ${_chips_touch} --now "2026-10-15 10:00" --locale pl)
            set_tests_properties(${_chips_test} PROPERTIES
                ENVIRONMENT "${_playground_env}"
                TIMEOUT ${_playground_timeout} FAIL_REGULAR_EXPRESSION "TypeError;ReferenceError;Binding loop detected;SELFTEST FAIL")
        endforeach()
        # Spell checking in the real editor (`--editor-script spelltest`, qml/dev/SpellingSelfTest.qml)
        # on word lists: the mark, a right-click (a finger's tap) opening the corrections, one
        # replacing the word (undo), "Add to dictionary", "Ignore", syntax never marked, off.
        foreach(_spell "tst_editor_qml_spelling;1280x800;" "tst_editor_qml_spelling_touch;412x915;--touch")
            list(GET _spell 0 _spell_test)
            list(GET _spell 1 _spell_size)
            list(GET _spell 2 _spell_touch)
            add_test(NAME ${_spell_test}
                COMMAND brulion --editor --editor-script spelltest --no-single-instance
                    --size ${_spell_size} ${_spell_touch} --now "2026-10-15 10:00" --locale pl)
            set_tests_properties(${_spell_test} PROPERTIES
                ENVIRONMENT "${_playground_env}"
                TIMEOUT ${_playground_timeout} FAIL_REGULAR_EXPRESSION "TypeError;ReferenceError;Binding loop detected;SELFTEST FAIL")
        endforeach()
        # A table's rows and columns (`--editor-script tabletest`, qml/dev/TableSelfTest.qml): the
        # cell's block menu (a right-click, the toolbar's "More"), new cells edited with the keys,
        # Alt+arrows and Ctrl+Enter, the alignment, deleting; formulas following, undo.
        foreach(_table "tst_editor_qml_table;1280x800;" "tst_editor_qml_table_touch;412x915;--touch")
            list(GET _table 0 _table_test)
            list(GET _table 1 _table_size)
            list(GET _table 2 _table_touch)
            add_test(NAME ${_table_test}
                COMMAND brulion --editor --editor-script tabletest --no-single-instance
                    --size ${_table_size} ${_table_touch} --now "2026-10-15 10:00" --locale pl)
            set_tests_properties(${_table_test} PROPERTIES
                ENVIRONMENT "${_playground_env}"
                TIMEOUT ${_playground_timeout} FAIL_REGULAR_EXPRESSION "TypeError;ReferenceError;Binding loop detected;SELFTEST FAIL")
        endforeach()
        # The page properties panel (`--editor-script propstest`, qml/dev/PropertiesSelfTest.qml):
        # its header tapped open, typed fields with real keys (text, number "3,5", checkbox, a date
        # from the dialog's "Tomorrow", list items with Enter / Backspace / ×), the row's menu (rename,
        # type, remove + "Undo"), a key from the suggestions, the first property of a page without
        # any; a phone (--touch): stacked rows, 44 px targets.
        foreach(_props "tst_editor_qml_properties;1280x800;" "tst_editor_qml_properties_touch;412x915;--touch")
            list(GET _props 0 _props_test)
            list(GET _props 1 _props_size)
            list(GET _props 2 _props_touch)
            add_test(NAME ${_props_test}
                COMMAND brulion --editor --editor-script propstest --no-single-instance
                    --size ${_props_size} ${_props_touch} --now "2026-10-15 10:00" --locale pl)
            set_tests_properties(${_props_test} PROPERTIES
                ENVIRONMENT "${_playground_env}"
                TIMEOUT ${_playground_timeout} FAIL_REGULAR_EXPRESSION "TypeError;ReferenceError;Binding loop detected;SELFTEST FAIL")
        endforeach()
        # Reading mode (`--editor-script readingtest`, qml/dev/ReadingSelfTest.qml): PageController's
        # readOnly with real clicks / taps — text and a checkbox edit nothing (the toast with
        # "Edit"), a link opens, the block menu without Cut, Move and Delete, Delete and Enter on a
        # selected block change nothing, "Edit" leaves the mode; the file as written throughout.
        foreach(_reading "tst_editor_qml_reading;1280x800;" "tst_editor_qml_reading_touch;412x915;--touch")
            list(GET _reading 0 _reading_test)
            list(GET _reading 1 _reading_size)
            list(GET _reading 2 _reading_touch)
            add_test(NAME ${_reading_test}
                COMMAND brulion --editor --editor-script readingtest --no-single-instance
                    --size ${_reading_size} ${_reading_touch} --now "2026-10-15 10:00" --locale pl)
            set_tests_properties(${_reading_test} PROPERTIES
                ENVIRONMENT "${_playground_env}"
                TIMEOUT ${_playground_timeout} FAIL_REGULAR_EXPRESSION "TypeError;ReferenceError;Binding loop detected;SELFTEST FAIL")
        endforeach()
        # The new look's margin (`--editor-script margintest --new-look`, qml/dev/MarginSelfTest.qml):
        # an overdue task's and a reminder's ticks (none on a plain block), their colours, the
        # desktop's label, the rule; a click / tap on a tick opening its due date's menu, its
        # reminder's dialog; the edited block's dot, a typed reminder's tick — on the QML editor (a
        # desktop, a phone) and on the page drawn by Atrament.
        set(_margin_atrament "")
        if(TARGET brulion_editor_atrament)
            set(_margin_atrament "tst_editor_qml_margin_atrament|1280x800|--atrament-editor")
        endif()
        foreach(_margin "tst_editor_qml_margin|1280x800|" "tst_editor_qml_margin_touch|412x915|--touch" ${_margin_atrament})
            string(REPLACE "|" ";" _margin "${_margin}")
            list(GET _margin 0 _margin_test)
            list(GET _margin 1 _margin_size)
            list(GET _margin 2 _margin_extra)
            add_test(NAME ${_margin_test}
                COMMAND brulion --editor --editor-script margintest --new-look --no-single-instance
                    --size ${_margin_size} ${_margin_extra} --now "2026-10-15 10:00" --locale pl)
            set_tests_properties(${_margin_test} PROPERTIES
                ENVIRONMENT "${_playground_env}"
                TIMEOUT ${_playground_timeout} FAIL_REGULAR_EXPRESSION "TypeError;ReferenceError;Binding loop detected;SELFTEST FAIL")
        endforeach()
        # "/Scan document" (`--editor-script scantest`, qml/dev/ScanSelfTest.qml): typed with real
        # keys, the sample photo's corners found, a corner dragged with the mouse / a finger, Done,
        # Save — one PDF embedded at the caret —, a second scan asked about and thrown away.
        foreach(_scan "tst_editor_qml_scan;1280x800;" "tst_editor_qml_scan_touch;412x915;--touch")
            list(GET _scan 0 _scan_test)
            list(GET _scan 1 _scan_size)
            list(GET _scan 2 _scan_touch)
            add_test(NAME ${_scan_test}
                COMMAND brulion --editor --editor-script scantest --no-single-instance
                    --size ${_scan_size} ${_scan_touch} --now "2026-10-15 10:00" --locale pl)
            set_tests_properties(${_scan_test} PROPERTIES
                ENVIRONMENT "${_playground_env}"
                TIMEOUT ${_playground_timeout} FAIL_REGULAR_EXPRESSION "TypeError;ReferenceError;Binding loop detected;SELFTEST FAIL")
        endforeach()
        # The editor's self-test against the page drawn by Atrament (`--editor-script atramenttest`,
        # qml/dev/AtramentSelfTest.qml; docs/ATRAMENT.md M2's gate): `selftest`'s outline and keys
        # parts with real keys, typed letters and composed words through the window to the
        # AtramentView — clicks editing at the character, splitting, merging, undo, the suggestions
        # under Atrament's caret, Esc, folds, zooms, pastes, a composed word kept from the page, a
        # block scrolled far away. Only where the app draws the editor with Atrament.
        if(TARGET brulion_editor_atrament)
            foreach(_atr "tst_editor_qml_atrament;1280x800;" "tst_editor_qml_atrament_touch;412x915;--touch")
                list(GET _atr 0 _atr_test)
                list(GET _atr 1 _atr_size)
                list(GET _atr 2 _atr_touch)
                add_test(NAME ${_atr_test}
                    COMMAND brulion --editor --editor-script atramenttest --atrament-editor --no-single-instance
                        --size ${_atr_size} ${_atr_touch} --now "2026-10-15 10:00" --locale pl)
                set_tests_properties(${_atr_test} PROPERTIES
                    ENVIRONMENT "${_playground_env}"
                    TIMEOUT ${_playground_timeout} FAIL_REGULAR_EXPRESSION "TypeError;ReferenceError;Binding loop detected;SELFTEST FAIL")
            endforeach()
            # `tabletest`'s checks against a table drawn by Atrament (`--editor-script atramenttabletest`,
            # qml/dev/AtramentTableSelfTest.qml): the cell's block menu, new cells edited after it, the
            # keys in a cell, sorting, the filter row, CSV, the cell selection, the touch toolbar's tools.
            foreach(_atrt "tst_editor_qml_atrament_table;1280x800;" "tst_editor_qml_atrament_table_touch;412x915;--touch")
                list(GET _atrt 0 _atrt_test)
                list(GET _atrt 1 _atrt_size)
                list(GET _atrt 2 _atrt_touch)
                add_test(NAME ${_atrt_test}
                    COMMAND brulion --editor --editor-script atramenttabletest --atrament-editor --no-single-instance
                        --size ${_atrt_size} ${_atrt_touch} --now "2026-10-15 10:00" --locale pl)
                set_tests_properties(${_atrt_test} PROPERTIES
                    ENVIRONMENT "${_playground_env}"
                    TIMEOUT ${_playground_timeout} FAIL_REGULAR_EXPRESSION "TypeError;ReferenceError;Binding loop detected;SELFTEST FAIL")
            endforeach()
        endif()
        # Path parts of a link to a page in a folder (`--editor-script linkpartstest`,
        # qml/dev/LinkPartsSelfTest.qml): [[Firma/Adam cośtam]] as two links — hover (one part
        # underlined), clicks / taps on a part, the page and the separator, the menus of a folder's
        # and a page's part (copied text read back), parts in a table cell, a property, an embed and
        # a query result, Alt+Enter (also in a cell), a simulated screen reader's link items; a phone
        # (--touch): the press underline, a long press, a flick that opens nothing.
        foreach(_parts "tst_editor_qml_linkparts;1280x800;" "tst_editor_qml_linkparts_touch;412x915;--touch")
            list(GET _parts 0 _parts_test)
            list(GET _parts 1 _parts_size)
            list(GET _parts 2 _parts_touch)
            add_test(NAME ${_parts_test}
                COMMAND brulion --editor --editor-script linkpartstest --no-single-instance
                    --size ${_parts_size} ${_parts_touch} --now "2026-10-15 10:00" --locale pl)
            set_tests_properties(${_parts_test} PROPERTIES
                ENVIRONMENT "${_playground_env}"
                TIMEOUT ${_playground_timeout} FAIL_REGULAR_EXPRESSION "TypeError;ReferenceError;Binding loop detected;SELFTEST FAIL")
        endforeach()
        # Links to blocks and headings (`--editor-script blocklinks`): the block menu's "Copy
        # link" from right-clicks on text and frames (desktop; also a title drawn above the
        # page's properties), a bullet's right-click / long press and the touch toolbar's "More"
        # (a block's — on a phone's keyboard, below a status bar —, a table cell's), the clipboard
        # read back, Ctrl+Shift+C (also in a cell),
        # following the copied links (scroll, select, flash, again after scrolling away), a missing
        # heading.
        foreach(_links "tst_editor_qml_blocklinks;1280x800;" "tst_editor_qml_blocklinks_touch;412x915;--touch")
            list(GET _links 0 _links_test)
            list(GET _links 1 _links_size)
            list(GET _links 2 _links_touch)
            add_test(NAME ${_links_test}
                COMMAND brulion --editor --editor-script blocklinks --no-single-instance
                    --size ${_links_size} ${_links_touch} --now "2026-10-15 10:00" --locale pl)
            set_tests_properties(${_links_test} PROPERTIES
                ENVIRONMENT "${_playground_env}"
                TIMEOUT ${_playground_timeout} FAIL_REGULAR_EXPRESSION "TypeError;ReferenceError;Binding loop detected;SELFTEST FAIL")
        endforeach()
        # Selecting and copying blocks (`--editor-script selectiontest`, qml/dev/SelectionSelfTest.qml):
        # keys (Esc, Shift+arrows also from an edited block, Ctrl+A twice, Ctrl+C / X / V, Delete,
        # Ctrl+Z, Alt+arrows, Tab), Shift+click, mouse drags (a document's paragraphs, the view's
        # edge scrolling), the block and text menus, the floating tools, in-block copies keeping
        # no-break spaces; with a finger (--touch): a long press, taps, the grips, a long press
        # dragged to the edge, Back, the toolbar's and the bullet menu's "Select". The clipboard is
        # read back.
        foreach(_sel "tst_editor_qml_selection;1280x800;" "tst_editor_qml_selection_touch;412x915;--touch")
            list(GET _sel 0 _sel_test)
            list(GET _sel 1 _sel_size)
            list(GET _sel 2 _sel_touch)
            add_test(NAME ${_sel_test}
                COMMAND brulion --editor --editor-script selectiontest --no-single-instance
                    --size ${_sel_size} ${_sel_touch} --now "2026-10-15 10:00" --locale pl)
            set_tests_properties(${_sel_test} PROPERTIES
                ENVIRONMENT "${_playground_env}"
                TIMEOUT ${_playground_timeout_long} FAIL_REGULAR_EXPRESSION "TypeError;ReferenceError;Binding loop detected;SELFTEST FAIL")
        endforeach()
        # Views following what they depend on (`--editor-script refreshtest`,
        # qml/dev/RefreshSelfTest.qml): a query's results replaced by as many rows of another
        # height, an embedded section changed in its own note, a date picker's today marker after
        # midnight, the reminder dialog after a language change, a calculation's results after the
        # window narrowed (also in a phone's touch layout). Each binding once read what it follows
        # with a bare `void x`, which qmlcachegen compiles away with the dependency.
        foreach(_refresh "tst_editor_qml_refresh;1280x800;" "tst_editor_qml_refresh_touch;412x915;--touch")
            list(GET _refresh 0 _refresh_test)
            list(GET _refresh 1 _refresh_size)
            list(GET _refresh 2 _refresh_touch)
            add_test(NAME ${_refresh_test}
                COMMAND brulion --editor --editor-script refreshtest --no-single-instance
                    --size ${_refresh_size} ${_refresh_touch} --now "2026-10-15 10:00" --locale pl)
            set_tests_properties(${_refresh_test} PROPERTIES
                ENVIRONMENT "${_playground_env}"
                TIMEOUT ${_playground_timeout} FAIL_REGULAR_EXPRESSION "TypeError;ReferenceError;Binding loop detected;SELFTEST FAIL")
        endforeach()
        # The touch toolbar docked on a simulated on-screen keyboard (`--editor-script keyboard`,
        # KeyboardInsets): a block in an outline and a document, a keyboard sliding in frame by
        # frame, the system hiding it while editing goes on, the caret, autocomplete, source mode
        # and a table cell above the toolbar, its buttons tapped with a finger.
        add_test(NAME tst_editor_qml_keyboard_touch
            COMMAND brulion --editor --editor-script keyboard --no-single-instance
                --size 412x915 --touch --keyboard 0 --now "2026-10-15 10:00" --locale pl)
        set_tests_properties(tst_editor_qml_keyboard_touch PROPERTIES
            ENVIRONMENT "${_playground_env}"
            TIMEOUT ${_playground_timeout} FAIL_REGULAR_EXPRESSION "TypeError;ReferenceError;Binding loop detected;SELFTEST FAIL")
    endif()
endif()
# A ```mermaid block drawn (MermaidView): status and translated messages, the shared layout cache,
# the size for the width, painting in the light and the dark theme (BRULION_MERMAID_SHOTS=<dir>
# saves the samples as PNG to look at).
brulion_add_test(tst_editor_mermaid
    SOURCES tst_editor_mermaid.cpp
    LIBS brulion_editor brulion_core_diagram)
# Tables and charts in the editor: sorting (one undo step, byte for byte, CRLF), the view's filters,
# CSV out and in, a ```chart block's chartData following its table, ChartView laid out and painted
# (BRULION_CHART_SHOTS=<dir> saves the charts as PNG).
brulion_add_test(tst_editor_tables
    SOURCES tst_editor_tables.cpp
    LIBS brulion_editor brulion_core_chart brulion_core_diagram)
# What an index change renders again in an open page (BlockListModel::followIndex()): rows follow
# what they read of other notes, an unrelated note's edit changes nothing, an inactive controller
# catches up once.
brulion_add_test(tst_editor_indexrender
    SOURCES tst_editor_indexrender.cpp
    LIBS brulion_editor)
# RenderedTextItem (Z10 stage A): a block's rendered text from RenderedText runs, compared with the
# rich-text path (QTextDocument lines and baselines, RichTextPills' shapes), its layouts, links,
# source positions, the cut after maximumLineCount lines, Polish text, emoji, a frame drawn.
brulion_add_test(tst_editor_renderedtext
    SOURCES tst_editor_renderedtext.cpp
    LIBS brulion_editor brulion_core_markdown)
# One item per page, its foundations (docs/UI.md "One item per page (Z10 stage C)"): RowHeightTree
# against a naive list (random edits of every kind, exact fixed-point sums), ScrollAnchor (what is
# on screen stays through height changes, edits, a removed and re-inserted anchor, folds, moves,
# the ends, "scroll to block"; random changes followed by uid) and PageRows on a list model and on
# BlockListModel with another device's changes merged in and folds.
brulion_add_test(tst_editor_rowheights
    SOURCES tst_editor_rowheights.cpp
    LIBS brulion_editor brulion_core_markdown)
# PageItem (one item per page, Z10 stage C): only the rows on screen laid out (also after a width
# change), the Flickable driven, the anchor keeping the screen through edits and measurements,
# "scroll to block" exact, rich rows hosted by a QML delegate and released, folds, links, a frame —
# offscreen with the software renderer (Qt Quick's QML module for the Flickable and the delegate).
get_filename_component(_brulion_editor_qml_root "${Qt6Qml_DIR}/../../../${QT6_INSTALL_QML}" ABSOLUTE)
brulion_add_test(tst_editor_pageitem
    SOURCES tst_editor_pageitem.cpp
    LIBS brulion_editor brulion_core_markdown Qt6::Qml Qt6::Quick)
set_tests_properties(tst_editor_pageitem PROPERTIES
    ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH}")
# JournalDayItem (journaldayitem.h): a journal day drawn by one item — which days it draws, the
# rows' geometry by BlockDelegate's formulas, what is under a point, links, hover, the model
# followed without laying unchanged texts out again, the sprites, a frame drawn offscreen.
brulion_add_test(tst_editor_journalday
    SOURCES tst_editor_journalday.cpp
    LIBS brulion_editor brulion_core_markdown)
# Extensions' input rules (b.app.inputRule: text replaced as it is typed, never in code, math or
# link targets, one undo step of its own) and styles of blocks by tag (b.app.tagStyle: the rows'
# tint).
brulion_add_test(tst_editor_inputrules
    SOURCES tst_editor_inputrules.cpp
    LIBS brulion_editor brulion_core_markdown brulion_core_calc brulion_core_text)
# The margin's ticks of the new look (BlockListModel's marginTicks, blockmargin.h): which states give
# a tick, their labels in each language, the links a click opens, the role told as the text or the
# day changes.
brulion_add_test(tst_editor_margin
    SOURCES tst_editor_margin.cpp
    LIBS brulion_editor brulion_core_markdown brulion_core_dates)

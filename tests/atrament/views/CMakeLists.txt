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
brulion_add_test(tst_atrament_searchfield SOURCES tst_atrament_searchfield.cpp LIBS brulion_views_atrament Qt6::Gui)
target_compile_definitions(tst_atrament_searchfield PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
brulion_add_test(tst_atrament_settings SOURCES tst_atrament_settings.cpp LIBS brulion_views_atrament Qt6::Gui)
brulion_add_test(tst_atrament_diff SOURCES tst_atrament_diff.cpp LIBS brulion_views_atrament Qt6::Gui)
brulion_add_test(tst_atrament_chatblocks SOURCES tst_atrament_chatblocks.cpp LIBS brulion_views_atrament)
brulion_add_test(tst_atrament_lookmap SOURCES tst_atrament_lookmap.cpp LIBS brulion_views_atrament)
brulion_add_test(tst_atrament_bottomnav SOURCES tst_atrament_bottomnav.cpp LIBS brulion_views_atrament Qt6::Gui)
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

# The Tasks view's rows drawn by Atrament in the real app (`--atrament-views`,
# qml/dev/TasksAtramentSelfTest.qml): a task's box ticking it off and on in its file, its status
# menu, a header folding its section, ↓ / Space / Enter. A fresh home each run.
if(TARGET brulion AND BRULION_DEV_QML_ENABLED AND NOT ANDROID AND NOT EMSCRIPTEN)
    set(_views_home ${CMAKE_CURRENT_BINARY_DIR}/views-atrament-home)
    brulion_test_profile(_views_profile views-atrament)
    add_test(NAME tst_views_qml_atrament_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_views_home} ${_views_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_home PROPERTIES FIXTURES_SETUP views_atrament_home)
    add_test(NAME tst_views_qml_atrament
        COMMAND brulion --demo --route tasks --editor-script tasks-atrament-selftest --atrament-views
            --no-single-instance --size 1000x800 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_views_home}/data;XDG_CONFIG_HOME=${_views_home}/config;XDG_CACHE_HOME=${_views_home}/cache;XDG_STATE_HOME=${_views_home}/state${_views_profile}"
        FIXTURES_REQUIRED views_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # The Search view's results drawn by Atrament (qml/dev/SearchAtramentSelfTest.qml): a query typed,
    # ↓ in the field, a result clicked.
    set(_search_home ${CMAKE_CURRENT_BINARY_DIR}/views-search-atrament-home)
    brulion_test_profile(_search_profile views-search-atrament)
    add_test(NAME tst_views_qml_atrament_search_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_search_home} ${_search_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_search_home PROPERTIES FIXTURES_SETUP views_search_atrament_home)
    add_test(NAME tst_views_qml_atrament_search
        COMMAND brulion --demo --route search --editor-script search-atrament-selftest --atrament-views
            --no-single-instance --size 1000x800 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_search PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_search_home}/data;XDG_CONFIG_HOME=${_search_home}/config;XDG_CACHE_HOME=${_search_home}/cache;XDG_STATE_HOME=${_search_home}/state${_search_profile}"
        FIXTURES_REQUIRED views_search_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # The phone's bottom navigation drawn by Atrament (qml/dev/BottomNavAtramentSelfTest.qml): the
    # capsule, the current pill, a tap opening Tasks.
    set(_bottomnav_home ${CMAKE_CURRENT_BINARY_DIR}/views-bottomnav-atrament-home)
    brulion_test_profile(_bottomnav_profile views-bottomnav-atrament)
    add_test(NAME tst_views_qml_atrament_bottomnav_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_bottomnav_home} ${_bottomnav_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_bottomnav_home PROPERTIES FIXTURES_SETUP views_bottomnav_atrament_home)
    add_test(NAME tst_views_qml_atrament_bottomnav
        COMMAND brulion --demo --route journals --editor-script bottomnav-atrament-selftest --atrament-views
            --touch --no-single-instance --size 412x915 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_bottomnav PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_bottomnav_home}/data;XDG_CONFIG_HOME=${_bottomnav_home}/config;XDG_CACHE_HOME=${_bottomnav_home}/cache;XDG_STATE_HOME=${_bottomnav_home}/state${_bottomnav_profile}"
        FIXTURES_REQUIRED views_bottomnav_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # The AI chat's messages drawn by Atrament (qml/dev/ChatAtramentSelfTest.qml): a conversation
    # written into the demo, its bubbles on their sides, a message's menu at the pointer, a link followed.
    set(_chat_home ${CMAKE_CURRENT_BINARY_DIR}/views-chat-atrament-home)
    brulion_test_profile(_chat_profile views-chat-atrament)
    add_test(NAME tst_views_qml_atrament_chat_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_chat_home} ${_chat_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_chat_home PROPERTIES FIXTURES_SETUP views_chat_atrament_home)
    add_test(NAME tst_views_qml_atrament_chat
        COMMAND brulion --demo --route "{\"view\":\"chat\",\"path\":\"AI/2026-10-14 Plan na jutro.md\"}"
            --editor-script chat-atrament-selftest --atrament-chat
            --no-single-instance --size 1000x800 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_chat PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_chat_home}/data;XDG_CONFIG_HOME=${_chat_home}/config;XDG_CACHE_HOME=${_chat_home}/cache;XDG_STATE_HOME=${_chat_home}/state${_chat_profile}"
        FIXTURES_REQUIRED views_chat_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # All pages drawn by Atrament (qml/dev/AllPagesAtramentSelfTest.qml): the pages drawn, ↓ from the
    # filter into the list, ↓, a page clicked.
    set(_pages_home ${CMAKE_CURRENT_BINARY_DIR}/views-pages-atrament-home)
    brulion_test_profile(_pages_profile views-pages-atrament)
    add_test(NAME tst_views_qml_atrament_pages_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_pages_home} ${_pages_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_pages_home PROPERTIES FIXTURES_SETUP views_pages_atrament_home)
    add_test(NAME tst_views_qml_atrament_pages
        COMMAND brulion --demo --route allPages --editor-script pages-atrament-selftest --atrament-views
            --no-single-instance --size 1000x800 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_pages PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_pages_home}/data;XDG_CONFIG_HOME=${_pages_home}/config;XDG_CACHE_HOME=${_pages_home}/cache;XDG_STATE_HOME=${_pages_home}/state${_pages_profile}"
        FIXTURES_REQUIRED views_pages_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # The tag list drawn by Atrament (qml/dev/TagsAtramentSelfTest.qml): the tags drawn, ↓ from the
    # filter into the list, ↓, a tag clicked.
    set(_tags_home ${CMAKE_CURRENT_BINARY_DIR}/views-tags-atrament-home)
    brulion_test_profile(_tags_profile views-tags-atrament)
    add_test(NAME tst_views_qml_atrament_tags_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_tags_home} ${_tags_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_tags_home PROPERTIES FIXTURES_SETUP views_tags_atrament_home)
    add_test(NAME tst_views_qml_atrament_tags
        COMMAND brulion --demo --route tags --editor-script tags-atrament-selftest --atrament-views
            --no-single-instance --size 1000x800 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_tags PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_tags_home}/data;XDG_CONFIG_HOME=${_tags_home}/config;XDG_CACHE_HOME=${_tags_home}/cache;XDG_STATE_HOME=${_tags_home}/state${_tags_profile}"
        FIXTURES_REQUIRED views_tags_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # The Calendar's agenda drawn by Atrament (qml/dev/AgendaAtramentSelfTest.qml): tomorrow's task
    # ticked off by its box, a day picked by its header, ↓ and Enter, the Journal button — with the
    # day panel beside the agenda (1200 px) and with the day's sheet over it (`_narrow`, 1000 px).
    foreach(_agenda IN ITEMS "agenda;1200x800" "agenda_narrow;1000x800")
        list(GET _agenda 0 _name)
        list(GET _agenda 1 _size)
        set(_agenda_home ${CMAKE_CURRENT_BINARY_DIR}/views-${_name}-atrament-home)
        brulion_test_profile(_agenda_profile views-${_name}-atrament)
        add_test(NAME tst_views_qml_atrament_${_name}_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_agenda_home} ${_agenda_profile_DIRS})
        set_tests_properties(tst_views_qml_atrament_${_name}_home PROPERTIES FIXTURES_SETUP views_${_name}_atrament_home)
        add_test(NAME tst_views_qml_atrament_${_name}
            COMMAND brulion --demo --route "{\"view\":\"calendar\",\"mode\":\"agenda\"}" --editor-script agenda-atrament-selftest
                --atrament-views --no-single-instance --size ${_size} --now "2026-10-14 10:00" --locale pl)
        set_tests_properties(tst_views_qml_atrament_${_name} PROPERTIES
            ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_agenda_home}/data;XDG_CONFIG_HOME=${_agenda_home}/config;XDG_CACHE_HOME=${_agenda_home}/cache;XDG_STATE_HOME=${_agenda_home}/state${_agenda_profile}"
            FIXTURES_REQUIRED views_${_name}_atrament_home TIMEOUT 300 PROCESSORS 2
            FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    endforeach()
    # Settings' General group drawn by Atrament (qml/dev/SettingsAtramentSelfTest.qml): as tall as
    # its rows, English and Polski picked by a click and →, Tab to the intro's button.
    set(_settings_home ${CMAKE_CURRENT_BINARY_DIR}/views-settings-atrament-home)
    brulion_test_profile(_settings_profile views-settings-atrament)
    add_test(NAME tst_views_qml_atrament_settings_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_settings_home} ${_settings_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_settings_home PROPERTIES FIXTURES_SETUP views_settings_atrament_home)
    add_test(NAME tst_views_qml_atrament_settings
        COMMAND brulion --demo --route "{\"view\":\"settings\",\"section\":\"general\"}" --editor-script settings-atrament-selftest
            --atrament-views --no-single-instance --size 1200x800 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_settings PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_settings_home}/data;XDG_CONFIG_HOME=${_settings_home}/config;XDG_CACHE_HOME=${_settings_home}/cache;XDG_STATE_HOME=${_settings_home}/state${_settings_profile}"
        FIXTURES_REQUIRED views_settings_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # Settings' Appearance group drawn by Atrament (qml/dev/SettingsAppearanceAtramentSelfTest.qml):
    # the theme's segments, an accent swatch, Reduce motion.
    set(_appearance_home ${CMAKE_CURRENT_BINARY_DIR}/views-appearance-atrament-home)
    brulion_test_profile(_appearance_profile views-appearance-atrament)
    add_test(NAME tst_views_qml_atrament_appearance_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_appearance_home} ${_appearance_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_appearance_home PROPERTIES FIXTURES_SETUP views_appearance_atrament_home)
    add_test(NAME tst_views_qml_atrament_appearance
        COMMAND brulion --demo --route "{\"view\":\"settings\",\"section\":\"appearance\"}" --editor-script appearance-atrament-selftest
            --atrament-views --no-single-instance --size 1200x900 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_appearance PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_appearance_home}/data;XDG_CONFIG_HOME=${_appearance_home}/config;XDG_CACHE_HOME=${_appearance_home}/cache;XDG_STATE_HOME=${_appearance_home}/state${_appearance_profile}"
        FIXTURES_REQUIRED views_appearance_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # Settings' Editor group drawn by Atrament (qml/dev/SettingsEditorAtramentSelfTest.qml): a number
    # chosen, the line spacing, a switch by its row.
    set(_editorsettings_home ${CMAKE_CURRENT_BINARY_DIR}/views-editorsettings-atrament-home)
    brulion_test_profile(_editorsettings_profile views-editorsettings-atrament)
    add_test(NAME tst_views_qml_atrament_editor_settings_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_editorsettings_home} ${_editorsettings_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_editor_settings_home PROPERTIES FIXTURES_SETUP views_editorsettings_atrament_home)
    add_test(NAME tst_views_qml_atrament_editor_settings
        COMMAND brulion --demo --route "{\"view\":\"settings\",\"section\":\"editor\"}" --editor-script editor-settings-atrament-selftest
            --atrament-views --no-single-instance --size 1200x900 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_editor_settings PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_editorsettings_home}/data;XDG_CONFIG_HOME=${_editorsettings_home}/config;XDG_CACHE_HOME=${_editorsettings_home}/cache;XDG_STATE_HOME=${_editorsettings_home}/state${_editorsettings_profile}"
        FIXTURES_REQUIRED views_editorsettings_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # Settings' Layout group drawn by Atrament (qml/dev/SettingsLayoutAtramentSelfTest.qml): a sidebar
    # entry's check box, a section's ↓, a bottom-navigation slot's menu.
    set(_layout_home ${CMAKE_CURRENT_BINARY_DIR}/views-layout-atrament-home)
    brulion_test_profile(_layout_profile views-layout-atrament)
    add_test(NAME tst_views_qml_atrament_layout_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_layout_home} ${_layout_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_layout_home PROPERTIES FIXTURES_SETUP views_layout_atrament_home)
    add_test(NAME tst_views_qml_atrament_layout
        COMMAND brulion --demo --route "{\"view\":\"settings\",\"section\":\"appearance\"}" --editor-script layout-atrament-selftest
            --atrament-views --no-single-instance --size 1200x900 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_layout PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_layout_home}/data;XDG_CONFIG_HOME=${_layout_home}/config;XDG_CACHE_HOME=${_layout_home}/cache;XDG_STATE_HOME=${_layout_home}/state${_layout_profile}"
        FIXTURES_REQUIRED views_layout_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # Settings' Notebook group drawn by Atrament (qml/dev/SettingsNotebookAtramentSelfTest.qml): a
    # folder typed and saved, a refused format's error, a choice of the notebook's config.
    set(_notebook_home ${CMAKE_CURRENT_BINARY_DIR}/views-notebooksettings-atrament-home)
    brulion_test_profile(_notebook_profile views-notebooksettings-atrament)
    add_test(NAME tst_views_qml_atrament_notebook_settings_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_notebook_home} ${_notebook_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_notebook_settings_home PROPERTIES FIXTURES_SETUP views_notebooksettings_atrament_home)
    add_test(NAME tst_views_qml_atrament_notebook_settings
        COMMAND brulion --demo --route "{\"view\":\"settings\",\"section\":\"vault\"}" --editor-script notebook-settings-atrament-selftest
            --atrament-views --no-single-instance --size 1200x900 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_notebook_settings PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_notebook_home}/data;XDG_CONFIG_HOME=${_notebook_home}/config;XDG_CACHE_HOME=${_notebook_home}/cache;XDG_STATE_HOME=${_notebook_home}/state${_notebook_profile}"
        FIXTURES_REQUIRED views_notebooksettings_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # Settings' Reminders group drawn by Atrament (qml/dev/SettingsRemindersAtramentSelfTest.qml): a
    # switch with its icon, the snooze, a sound's mode.
    set(_reminders_home ${CMAKE_CURRENT_BINARY_DIR}/views-remindersettings-atrament-home)
    brulion_test_profile(_reminders_profile views-remindersettings-atrament)
    add_test(NAME tst_views_qml_atrament_reminder_settings_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_reminders_home} ${_reminders_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_reminder_settings_home PROPERTIES FIXTURES_SETUP views_remindersettings_atrament_home)
    add_test(NAME tst_views_qml_atrament_reminder_settings
        COMMAND brulion --demo --route "{\"view\":\"settings\",\"section\":\"reminders\"}" --editor-script reminder-settings-atrament-selftest
            --atrament-views --no-single-instance --size 1200x900 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_reminder_settings PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_reminders_home}/data;XDG_CONFIG_HOME=${_reminders_home}/config;XDG_CACHE_HOME=${_reminders_home}/cache;XDG_STATE_HOME=${_reminders_home}/state${_reminders_profile}"
        FIXTURES_REQUIRED views_remindersettings_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # Settings' Application group drawn by Atrament (qml/dev/SettingsAppAtramentSelfTest.qml): a
    # switch by its row, a disabled one, the event log's button.
    set(_appsettings_home ${CMAKE_CURRENT_BINARY_DIR}/views-appsettings-atrament-home)
    brulion_test_profile(_appsettings_profile views-appsettings-atrament)
    add_test(NAME tst_views_qml_atrament_app_settings_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_appsettings_home} ${_appsettings_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_app_settings_home PROPERTIES FIXTURES_SETUP views_appsettings_atrament_home)
    add_test(NAME tst_views_qml_atrament_app_settings
        COMMAND brulion --demo --route "{\"view\":\"settings\",\"section\":\"app\"}" --editor-script app-settings-atrament-selftest
            --atrament-views --no-single-instance --size 1200x900 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_app_settings PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_appsettings_home}/data;XDG_CONFIG_HOME=${_appsettings_home}/config;XDG_CACHE_HOME=${_appsettings_home}/cache;XDG_STATE_HOME=${_appsettings_home}/state${_appsettings_profile}"
        FIXTURES_REQUIRED views_appsettings_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # Settings' Privacy section drawn by Atrament (qml/dev/SettingsPrivacyAtramentSelfTest.qml): the
    # PIN dialog, a choice, a switch of the section's own groups.
    set(_privacy_home ${CMAKE_CURRENT_BINARY_DIR}/views-privacysettings-atrament-home)
    brulion_test_profile(_privacy_profile views-privacysettings-atrament)
    add_test(NAME tst_views_qml_atrament_privacy_settings_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_privacy_home} ${_privacy_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_privacy_settings_home PROPERTIES FIXTURES_SETUP views_privacysettings_atrament_home)
    add_test(NAME tst_views_qml_atrament_privacy_settings
        COMMAND brulion --demo --route "{\"view\":\"settings\",\"section\":\"privacy\"}" --editor-script privacy-settings-atrament-selftest
            --atrament-views --no-single-instance --size 1200x900 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_privacy_settings PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_privacy_home}/data;XDG_CONFIG_HOME=${_privacy_home}/config;XDG_CACHE_HOME=${_privacy_home}/cache;XDG_STATE_HOME=${_privacy_home}/state${_privacy_profile}"
        FIXTURES_REQUIRED views_privacysettings_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # Settings' Automation card drawn by Atrament (qml/dev/SettingsAutomationAtramentSelfTest.qml):
    # the links' policy, the key made and shown.
    set(_automation_home ${CMAKE_CURRENT_BINARY_DIR}/views-automationsettings-atrament-home)
    brulion_test_profile(_automation_profile views-automationsettings-atrament)
    add_test(NAME tst_views_qml_atrament_automation_settings_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_automation_home} ${_automation_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_automation_settings_home PROPERTIES FIXTURES_SETUP views_automationsettings_atrament_home)
    add_test(NAME tst_views_qml_atrament_automation_settings
        COMMAND brulion --demo --route "{\"view\":\"settings\",\"section\":\"automation\"}" --editor-script automation-settings-atrament-selftest
            --atrament-views --no-single-instance --size 1200x900 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_automation_settings PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_automation_home}/data;XDG_CONFIG_HOME=${_automation_home}/config;XDG_CACHE_HOME=${_automation_home}/cache;XDG_STATE_HOME=${_automation_home}/state${_automation_profile}"
        FIXTURES_REQUIRED views_automationsettings_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # Settings' Backups section drawn by Atrament (qml/dev/SettingsBackupsAtramentSelfTest.qml): a
    # backup made and listed, how often.
    set(_backups_home ${CMAKE_CURRENT_BINARY_DIR}/views-backupsettings-atrament-home)
    brulion_test_profile(_backups_profile views-backupsettings-atrament)
    add_test(NAME tst_views_qml_atrament_backup_settings_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_backups_home} ${_backups_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_backup_settings_home PROPERTIES FIXTURES_SETUP views_backupsettings_atrament_home)
    add_test(NAME tst_views_qml_atrament_backup_settings
        COMMAND brulion --demo --route "{\"view\":\"settings\",\"section\":\"backups\"}" --editor-script backup-settings-atrament-selftest
            --atrament-views --no-single-instance --size 1200x900 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_backup_settings PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_backups_home}/data;XDG_CONFIG_HOME=${_backups_home}/config;XDG_CACHE_HOME=${_backups_home}/cache;XDG_STATE_HOME=${_backups_home}/state${_backups_profile}"
        FIXTURES_REQUIRED views_backupsettings_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # Settings' Sync card drawn by Atrament (qml/dev/SettingsSyncAtramentSelfTest.qml): its rows, the
    # sync center opened.
    set(_sync_home ${CMAKE_CURRENT_BINARY_DIR}/views-syncsettings-atrament-home)
    brulion_test_profile(_sync_profile views-syncsettings-atrament)
    add_test(NAME tst_views_qml_atrament_sync_settings_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_sync_home} ${_sync_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_sync_settings_home PROPERTIES FIXTURES_SETUP views_syncsettings_atrament_home)
    add_test(NAME tst_views_qml_atrament_sync_settings
        COMMAND brulion --demo --route "{\"view\":\"settings\",\"section\":\"sync\"}" --editor-script sync-settings-atrament-selftest
            --atrament-views --no-single-instance --size 1200x900 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_sync_settings PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_sync_home}/data;XDG_CONFIG_HOME=${_sync_home}/config;XDG_CACHE_HOME=${_sync_home}/cache;XDG_STATE_HOME=${_sync_home}/state${_sync_profile}"
        FIXTURES_REQUIRED views_syncsettings_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # Settings' search in attachments drawn by Atrament (qml/dev/SettingsSearchAtramentSelfTest.qml):
    # the search off and on by its row, Clear's confirmation.
    set(_searchset_home ${CMAKE_CURRENT_BINARY_DIR}/views-searchsettings-atrament-home)
    brulion_test_profile(_searchset_profile views-searchsettings-atrament)
    add_test(NAME tst_views_qml_atrament_search_settings_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_searchset_home} ${_searchset_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_search_settings_home PROPERTIES FIXTURES_SETUP views_searchsettings_atrament_home)
    add_test(NAME tst_views_qml_atrament_search_settings
        COMMAND brulion --demo --route "{\"view\":\"settings\",\"section\":\"search\"}" --editor-script search-settings-atrament-selftest
            --atrament-views --no-single-instance --size 1200x900 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_search_settings PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_searchset_home}/data;XDG_CONFIG_HOME=${_searchset_home}/config;XDG_CACHE_HOME=${_searchset_home}/cache;XDG_STATE_HOME=${_searchset_home}/state${_searchset_profile}"
        FIXTURES_REQUIRED views_searchsettings_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # Settings' keyboard shortcuts drawn by Atrament (qml/dev/SettingsShortcutsAtramentSelfTest.qml):
    # Change recording a command's new shortcut.
    set(_shortcuts_home ${CMAKE_CURRENT_BINARY_DIR}/views-shortcutsettings-atrament-home)
    brulion_test_profile(_shortcuts_profile views-shortcutsettings-atrament)
    add_test(NAME tst_views_qml_atrament_shortcut_settings_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_shortcuts_home} ${_shortcuts_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_shortcut_settings_home PROPERTIES FIXTURES_SETUP views_shortcutsettings_atrament_home)
    add_test(NAME tst_views_qml_atrament_shortcut_settings
        COMMAND brulion --demo --route "{\"view\":\"settings\",\"section\":\"shortcuts\"}" --editor-script shortcut-settings-atrament-selftest
            --atrament-views --no-single-instance --size 1200x900 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_shortcut_settings PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_shortcuts_home}/data;XDG_CONFIG_HOME=${_shortcuts_home}/config;XDG_CACHE_HOME=${_shortcuts_home}/cache;XDG_STATE_HOME=${_shortcuts_home}/state${_shortcuts_profile}"
        FIXTURES_REQUIRED views_shortcutsettings_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # Settings' Extensions group drawn by Atrament (qml/dev/SettingsExtensionsAtramentSelfTest.qml):
    # Habits by its row, a flashcards setting typed and saved.
    set(_extset_home ${CMAKE_CURRENT_BINARY_DIR}/views-extensionsettings-atrament-home)
    brulion_test_profile(_extset_profile views-extensionsettings-atrament)
    add_test(NAME tst_views_qml_atrament_extension_settings_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_extset_home} ${_extset_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_extension_settings_home PROPERTIES FIXTURES_SETUP views_extensionsettings_atrament_home)
    add_test(NAME tst_views_qml_atrament_extension_settings
        COMMAND brulion --demo --route "{\"view\":\"settings\",\"section\":\"extensions\"}" --editor-script extension-settings-atrament-selftest
            --atrament-views --no-single-instance --size 1200x900 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_extension_settings PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_extset_home}/data;XDG_CONFIG_HOME=${_extset_home}/config;XDG_CACHE_HOME=${_extset_home}/cache;XDG_STATE_HOME=${_extset_home}/state${_extset_profile}"
        FIXTURES_REQUIRED views_extensionsettings_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # Settings' AI group drawn by Atrament (qml/dev/SettingsAiAtramentSelfTest.qml): the provider, a
    # model's name typed, the chat's notifications.
    set(_aiset_home ${CMAKE_CURRENT_BINARY_DIR}/views-aisettings-atrament-home)
    brulion_test_profile(_aiset_profile views-aisettings-atrament)
    add_test(NAME tst_views_qml_atrament_ai_settings_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_aiset_home} ${_aiset_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_ai_settings_home PROPERTIES FIXTURES_SETUP views_aisettings_atrament_home)
    add_test(NAME tst_views_qml_atrament_ai_settings
        COMMAND brulion --demo --route "{\"view\":\"settings\",\"section\":\"extensions\"}" --editor-script ai-settings-atrament-selftest
            --atrament-views --no-single-instance --size 1200x900 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_ai_settings PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_aiset_home}/data;XDG_CONFIG_HOME=${_aiset_home}/config;XDG_CACHE_HOME=${_aiset_home}/cache;XDG_STATE_HOME=${_aiset_home}/state${_aiset_profile}"
        FIXTURES_REQUIRED views_aisettings_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # The Calendar's month drawn by Atrament (qml/dev/MonthAtramentSelfTest.qml): a day selected by
    # a click, →, PageDown / PageUp, a pill opening its entry.
    set(_month_home ${CMAKE_CURRENT_BINARY_DIR}/views-month-atrament-home)
    brulion_test_profile(_month_profile views-month-atrament)
    add_test(NAME tst_views_qml_atrament_month_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_month_home} ${_month_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_month_home PROPERTIES FIXTURES_SETUP views_month_atrament_home)
    add_test(NAME tst_views_qml_atrament_month
        COMMAND brulion --demo --route "{\"view\":\"calendar\",\"mode\":\"month\"}" --editor-script month-atrament-selftest
            --atrament-views --no-single-instance --size 1200x800 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_month PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_month_home}/data;XDG_CONFIG_HOME=${_month_home}/config;XDG_CACHE_HOME=${_month_home}/cache;XDG_STATE_HOME=${_month_home}/state${_month_profile}"
        FIXTURES_REQUIRED views_month_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # The Calendar's week drawn by Atrament (qml/dev/WeekAtramentSelfTest.qml): a day's head
    # clicked, →, PageDown / PageUp, a timed entry opening it.
    set(_week_home ${CMAKE_CURRENT_BINARY_DIR}/views-week-atrament-home)
    brulion_test_profile(_week_profile views-week-atrament)
    add_test(NAME tst_views_qml_atrament_week_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_week_home} ${_week_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_week_home PROPERTIES FIXTURES_SETUP views_week_atrament_home)
    add_test(NAME tst_views_qml_atrament_week
        COMMAND brulion --demo --route "{\"view\":\"calendar\",\"mode\":\"week\"}" --editor-script week-atrament-selftest
            --atrament-views --no-single-instance --size 1200x800 --now "2026-10-14 10:00" --locale pl)
    set_tests_properties(tst_views_qml_atrament_week PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_week_home}/data;XDG_CONFIG_HOME=${_week_home}/config;XDG_CACHE_HOME=${_week_home}/cache;XDG_STATE_HOME=${_week_home}/state${_week_profile}"
        FIXTURES_REQUIRED views_week_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # Code mode's file viewer with its lines drawn by Atrament, in the gallery
    # (qml/dev/CodeFileAtramentSelfTest.qml; tests/data/code/kalkulator.py): a click, Shift+click, the
    # bar's Copy and Ctrl+C, a drag over the numbers, a right-click's menu, Esc, Ctrl+F, a line shown.
    set(_codefile_home ${CMAKE_CURRENT_BINARY_DIR}/views-codefile-atrament-home)
    brulion_test_profile(_codefile_profile views-codefile-atrament)
    add_test(NAME tst_views_qml_atrament_codefile_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_codefile_home} ${_codefile_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_codefile_home PROPERTIES FIXTURES_SETUP views_codefile_atrament_home)
    add_test(NAME tst_views_qml_atrament_codefile
        COMMAND brulion --gallery --section codefile --editor-script codefile-atrament-selftest --atrament-views
            --no-single-instance --size 1200x800 --locale pl)
    set_tests_properties(tst_views_qml_atrament_codefile PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};BRULION_SELFTEST_DATA_DIR=${PROJECT_SOURCE_DIR}/tests/data;XDG_DATA_HOME=${_codefile_home}/data;XDG_CONFIG_HOME=${_codefile_home}/config;XDG_CACHE_HOME=${_codefile_home}/cache;XDG_STATE_HOME=${_codefile_home}/state${_codefile_profile}"
        FIXTURES_REQUIRED views_codefile_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
    # Code mode's diff drawn by Atrament (qml/dev/GitDiffAtramentSelfTest.qml, the gallery's "gitdiff"):
    # a hunk's Stage, lines selected by a click and Shift+click, Esc, the unchanged lines shown, a match.
    set(_diff_home ${CMAKE_CURRENT_BINARY_DIR}/views-diff-atrament-home)
    brulion_test_profile(_diff_profile views-diff-atrament)
    add_test(NAME tst_views_qml_atrament_diff_home COMMAND ${CMAKE_COMMAND} -E rm -rf ${_diff_home} ${_diff_profile_DIRS})
    set_tests_properties(tst_views_qml_atrament_diff_home PROPERTIES FIXTURES_SETUP views_diff_atrament_home)
    add_test(NAME tst_views_qml_atrament_diff
        COMMAND brulion --gallery --section gitdiff --editor-script gitdiff-atrament-selftest --atrament-views
            --no-single-instance --size 1200x800 --locale pl)
    set_tests_properties(tst_views_qml_atrament_diff PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_FORCE_STDERR_LOGGING=1;QML_IMPORT_PATH=${BRULION_TEST_QML_IMPORT_PATH};XDG_DATA_HOME=${_diff_home}/data;XDG_CONFIG_HOME=${_diff_home}/config;XDG_CACHE_HOME=${_diff_home}/cache;XDG_STATE_HOME=${_diff_home}/state${_diff_profile}"
        FIXTURES_REQUIRED views_diff_atrament_home TIMEOUT 300 PROCESSORS 2
        FAIL_REGULAR_EXPRESSION "SELFTEST FAIL;TypeError;ReferenceError;Binding loop detected")
endif()

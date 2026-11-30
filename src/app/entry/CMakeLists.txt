# brulion_app_entry — makeApp / openApp (appentry.h): the notebook opened by the shell's Workspace in
# C++, the journal (JournalView over JournalListModel) as the root view. No QML is loaded.
qt_add_library(brulion_app_entry STATIC appentry.h appentry.cpp)
target_include_directories(brulion_app_entry PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
target_link_libraries(brulion_app_entry
    PUBLIC Qt6::Core brulion_atrament_ui
    PRIVATE brulion_shell brulion_content brulion_editor_atrament brulion_editor_model brulion_core_notebook
            brulion_platform)
brulion_set_warnings(brulion_app_entry)


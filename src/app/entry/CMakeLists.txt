# brulion_app_entry — makeApp / openApp (appentry.h): the notebook opened by the shell's Workspace in
# C++, the journal (JournalView over JournalListModel) as the root view. No QML is loaded.
qt_add_library(brulion_app_entry STATIC appentry.h appentry.cpp)
target_include_directories(brulion_app_entry PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
target_link_libraries(brulion_app_entry
    PUBLIC Qt6::Core brulion_atrament_ui
    PRIVATE brulion_shell brulion_content brulion_editor_atrament brulion_editor_model brulion_core_notebook brulion_core_dates
            brulion_platform)
brulion_set_warnings(brulion_app_entry)

# brulion-atrament — the entry on Linux (linux/main.cpp): Atrament's Wayland platform (X11 without a
# compositor), Qt's loop as its rounds. M4's gate is measured on it (tst_atrament_m4gate).
if(TARGET brulion_atrament_qtdispatcher AND (TARGET brulion_atrament_wayland OR TARGET brulion_atrament_x11))
    # (Its start from the command line, tested apart: tst_app_entry_linux.)
    qt_add_library(brulion_app_entry_linux STATIC linux/linuxstart.h linux/linuxstart.cpp)
    target_include_directories(brulion_app_entry_linux PUBLIC ${CMAKE_CURRENT_SOURCE_DIR}/linux)
    target_link_libraries(brulion_app_entry_linux PUBLIC brulion_app_entry Qt6::Core)
    brulion_set_warnings(brulion_app_entry_linux)
    qt_add_executable(brulion-atrament linux/main.cpp)
    target_link_libraries(brulion-atrament PRIVATE brulion_app_entry_linux brulion_atrament_qtdispatcher brulion_ipc)
    if(TARGET brulion_atrament_wayland)
        target_link_libraries(brulion-atrament PRIVATE brulion_atrament_wayland)
        target_compile_definitions(brulion-atrament PRIVATE BRULION_ENTRY_WAYLAND)
    endif()
    if(TARGET brulion_atrament_x11)
        target_link_libraries(brulion-atrament PRIVATE brulion_atrament_x11)
        target_compile_definitions(brulion-atrament PRIVATE BRULION_ENTRY_X11)
    endif()
    # (Only the shared libraries its code uses: the static libraries' link interfaces name Qt
    # Quick, Multimedia… for their other objects — M4's gate measures what is loaded.)
    target_link_options(brulion-atrament PRIVATE LINKER:--as-needed)
    target_compile_definitions(brulion-atrament PRIVATE BRULION_ATRAMENT_FONTS="${PROJECT_SOURCE_DIR}/assets/fonts")
    brulion_set_warnings(brulion-atrament)
endif()

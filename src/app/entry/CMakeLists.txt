# brulion_app_entry — makeApp / openApp (appentry.h): the notebook opened by the shell's Workspace in
# C++, the journal (JournalView over JournalListModel) as the root view. No QML is loaded.
qt_add_library(brulion_app_entry STATIC appentry.h appentry.cpp)
target_include_directories(brulion_app_entry PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
# (The theme's tokens, views/atrament/lookmap.h: a header; the views' library itself not linked.)
target_include_directories(brulion_app_entry PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/../views/atrament)
target_link_libraries(brulion_app_entry
    PUBLIC Qt6::Core brulion_atrament_ui
    PRIVATE brulion_shell brulion_content brulion_editor_atrament brulion_editor_model brulion_core_notebook brulion_core_dates
            brulion_platform)
brulion_set_warnings(brulion_app_entry)

# brulion-atrament — the entry on Linux (linux/main.cpp): Atrament's Wayland platform (X11 without a
# compositor), Qt's loop as its rounds. M4's gate is measured on it (tst_atrament_m4gate).
if(TARGET brulion_atrament_qtloophost AND (TARGET brulion_atrament_wayland OR TARGET brulion_atrament_x11))
    # (Its start from the command line, tested apart: tst_app_entry_linux.)
    qt_add_library(brulion_app_entry_linux STATIC linux/linuxstart.h linux/linuxstart.cpp)
    target_include_directories(brulion_app_entry_linux PUBLIC ${CMAKE_CURRENT_SOURCE_DIR}/linux)
    target_link_libraries(brulion_app_entry_linux PUBLIC brulion_app_entry Qt6::Core)
    brulion_set_warnings(brulion_app_entry_linux)
    qt_add_executable(brulion-atrament linux/main.cpp)
    target_link_libraries(brulion-atrament PRIVATE brulion_app_entry_linux brulion_atrament_qtloophost brulion_ipc)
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
    # Installed only when asked (the packages ship the Qt Quick app): the program and the fonts it
    # finds beside it (linuxstart.h fontsFolder: <prefix>/share/brulion/fonts).
    option(BRULION_INSTALL_ATRAMENT_ENTRY "Install brulion-atrament and its fonts (the app's entry without Qt Quick)" OFF)
    if(BRULION_INSTALL_ATRAMENT_ENTRY)
        include(GNUInstallDirs)
        # (No build-tree RPATH to rewrite at install: linked --as-needed, the program's RUNPATH is
        # not the one CMake recorded, and the toolchain gives it the libraries' places itself.)
        set_target_properties(brulion-atrament PROPERTIES SKIP_BUILD_RPATH TRUE)
        install(TARGETS brulion-atrament RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})
        install(DIRECTORY ${PROJECT_SOURCE_DIR}/assets/fonts/ DESTINATION ${CMAKE_INSTALL_DATADIR}/brulion/fonts
            FILES_MATCHING PATTERN "*.ttf" PATTERN "*.otf" PATTERN "*.ttc")
    endif()
endif()

# libbrulionatrament.so — the entry on Android (android/brulionprogram.cpp): the program the view of
# Atrament's own Android platform shows (android/androidprogram.h), QtCore riding the main looper.
# Packaged with QtCore only by scripts/atrament-android-app.sh (src/app/entry/android/apk).
if(ANDROID AND TARGET brulion_atrament_android_ndk AND TARGET brulion_atrament_qtloop)
    add_library(brulionatrament SHARED android/brulionprogram.cpp)
    target_link_libraries(brulionatrament PRIVATE brulion_app_entry brulion_atrament_android_ndk brulion_atrament_qtloop)
    # (Only the shared libraries its code uses — M4's gate — and only JNI's entry points out: the
    # static libraries' symbols hidden, so what nothing reaches is collected.)
    target_link_options(brulionatrament PRIVATE LINKER:--as-needed -Wl,--gc-sections -Wl,--exclude-libs,ALL)
    # (The functions its start runs laid out first: cmake/startup-order-atrament.txt, written from
    # brulion-atrament's start by scripts/startup-order.py --atrament — the same C++.)
    brulion_order_startup(brulionatrament startup-order-atrament.txt)
    brulion_set_warnings(brulionatrament)
endif()

# brulion-atrament.exe — the entry on Windows (windows/main.cpp): Atrament's Win32 platform, Qt's own
# loop (QEventDispatcherWin32 dispatches the Atrament windows' messages; the platform's tasks and
# timers run under it), UI Automation. Its start from the command line is the Linux entry's
# (linux/linuxstart.cpp: nothing in it is Linux's). Tested by tst_app_entry_windows.
if(TARGET brulion_atrament_win32)
    qt_add_executable(brulion-atrament windows/main.cpp linux/linuxstart.h linux/linuxstart.cpp)
    target_include_directories(brulion-atrament PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/linux)
    target_link_libraries(brulion-atrament PRIVATE brulion_app_entry brulion_atrament_win32 brulion_ipc Qt6::Core)
    target_compile_definitions(brulion-atrament PRIVATE BRULION_ATRAMENT_FONTS="${PROJECT_SOURCE_DIR}/assets/fonts")
    brulion_set_warnings(brulion-atrament)
    # Installed only when asked, as on Linux (the packages ship the Qt Quick app): bin/ and the fonts
    # it finds from there (linuxstart.h fontsFolder: <prefix>/share/brulion/fonts).
    option(BRULION_INSTALL_ATRAMENT_ENTRY "Install brulion-atrament and its fonts (the app's entry without Qt Quick)" OFF)
    if(BRULION_INSTALL_ATRAMENT_ENTRY)
        include(GNUInstallDirs)
        install(TARGETS brulion-atrament RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})
        install(DIRECTORY ${PROJECT_SOURCE_DIR}/assets/fonts/ DESTINATION ${CMAKE_INSTALL_DATADIR}/brulion/fonts
            FILES_MATCHING PATTERN "*.ttf" PATTERN "*.otf" PATTERN "*.ttc")
    endif()
endif()

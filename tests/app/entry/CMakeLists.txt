# The app's entry without Qt Quick (src/app/entry, docs/ATRAMENT.md "The app's entry"): makeApp over
# a notebook, openApp's journal in a window of Atrament's test platform.
if(TARGET brulion_app_entry)
    brulion_add_test(tst_app_entry SOURCES tst_app_entry.cpp LIBS brulion_app_entry brulion_editor_model)
    # (The app's Polish translation, as the Qt app's build makes it: src/app/brulion_pl.qm.)
    target_compile_definitions(tst_app_entry PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}"
        BRULION_APP_BINARY_DIR="${PROJECT_BINARY_DIR}/src/app")
    # (qt_add_translations makes its lrelease target at the app's directory's end: named, not tested.)
    if(TARGET brulion)
        add_dependencies(tst_app_entry ${PROJECT_NAME}_lrelease)
    endif()
endif()
# The Linux entry's start (src/app/entry/linux/linuxstart.h): the command line, the profile's
# folders, the fonts' folder.
if(TARGET brulion_app_entry_linux)
    brulion_add_test(tst_app_entry_linux SOURCES tst_app_entry_linux.cpp LIBS brulion_app_entry_linux)
    target_compile_definitions(tst_app_entry_linux PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
endif()
# The Windows entry (src/app/entry/windows/main.cpp): brulion-atrament.exe started, its window shown,
# closed, the process ended with 0; no Qt Quick loaded.
if(TARGET brulion-atrament AND WIN32)
    brulion_add_test(tst_app_entry_windows SOURCES tst_app_entry_windows.cpp LIBS Qt6::Core psapi)
    target_compile_definitions(tst_app_entry_windows PRIVATE BRULION_ATRAMENT_EXE="$<TARGET_FILE:brulion-atrament>")
    add_dependencies(tst_app_entry_windows brulion-atrament)
endif()

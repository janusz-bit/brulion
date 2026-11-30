# The app's entry without Qt Quick (src/app/entry, docs/ATRAMENT.md "The app's entry"): makeApp over
# a notebook, openApp's journal in a window of Atrament's test platform.
if(TARGET brulion_app_entry)
    brulion_add_test(tst_app_entry SOURCES tst_app_entry.cpp LIBS brulion_app_entry)
    target_compile_definitions(tst_app_entry PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
endif()
# The Linux entry's start (src/app/entry/linux/linuxstart.h): the command line, the profile's
# folders, the fonts' folder.
if(TARGET brulion_app_entry_linux)
    brulion_add_test(tst_app_entry_linux SOURCES tst_app_entry_linux.cpp LIBS brulion_app_entry_linux)
    target_compile_definitions(tst_app_entry_linux PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
endif()

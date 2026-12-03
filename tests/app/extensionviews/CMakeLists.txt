# An extension's view drawn by Atrament (src/app/extensionviews/atrament): an extension page of a
# notebook rendered by the shell's ExtensionViewModel, drawn on Atrament's test platform.
if(TARGET brulion_extensionviews_atrament)
    brulion_add_test(tst_atrament_extensionview SOURCES tst_atrament_extensionview.cpp
        LIBS brulion_extensionviews_atrament brulion_platform brulion_core_index brulion_core_vault Qt6::Gui)
    target_compile_definitions(tst_atrament_extensionview PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
    set_tests_properties(tst_atrament_extensionview PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen")
endif()

# Extension pages drawn by Atrament in the real app (qml/dev/ExtensionAtramentSelfTest.qml; the
# runner of tests/atrament/views), on a desktop and on a phone. The habits': their header and pager,
# the next month and the way back by clicks, → and Page Up, "Add habit" asking its form. The gym's
# (switched on by the test): a workout started, a weight typed into its stepper, a set added and its
# rest timer skipped, the Progress tab. The flashcards' (switched on too): the review by "Study",
# Space, 3, Escape.
if(TARGET brulion AND TARGET brulion_extensionviews_atrament AND COMMAND brulion_atrament_selftest
   AND BRULION_DEV_QML_ENABLED AND NOT ANDROID AND NOT EMSCRIPTEN)
    brulion_atrament_selftest(tst_extensionviews_qml_atrament PHONE
        ARGS --demo --route habits --editor-script extension-atrament-selftest --atrament-views
            --size 1000x800 --now "2026-10-14 10:00")
    brulion_atrament_selftest(tst_extensionviews_qml_atrament_gym PHONE
        ARGS --demo --route gym --editor-script extension-atrament-selftest --atrament-views
            --size 1000x800 --now "2026-10-14 10:00")
    brulion_atrament_selftest(tst_extensionviews_qml_atrament_flashcards PHONE
        ARGS --demo --route flashcards --editor-script extension-atrament-selftest --atrament-views
            --size 1000x800 --now "2026-10-14 10:00")
endif()

# An extension's view drawn by Atrament (src/app/extensionviews/atrament): an extension page of a
# notebook rendered by the shell's ExtensionViewModel, drawn on Atrament's test platform.
if(TARGET brulion_extensionviews_atrament)
    brulion_add_test(tst_atrament_extensionview SOURCES tst_atrament_extensionview.cpp
        LIBS brulion_extensionviews_atrament brulion_core_index brulion_core_vault Qt6::Gui)
    target_compile_definitions(tst_atrament_extensionview PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
    set_tests_properties(tst_atrament_extensionview PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen")
endif()

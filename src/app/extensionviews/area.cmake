# Extension views drawn by Atrament (docs/EXTENSIONS.md "Views drawn by Atrament", docs/ATRAMENT.md
# "Extension views (stream 8)"; included by src/app/CMakeLists.txt in its scope, so paths are
# relative to src/app): the brulion_extensionviews_atrament library — ExtensionPageView, an
# extension's view (brulion.view, brulion.ui) over the shell's ExtensionViewModel — where the block editor and
# the views drawn by Atrament are built (it draws with their task box, icons and rendered spans).
# AtramentView (ui/atramentviews.cpp) shows it as `view: "extension"`
# (BRULION_HAS_EXTENSION_VIEWS_ATRAMENT); ShellExtensionView.qml loads
# qml/shell/ExtensionAtramentLines.qml with AppSettings.viewsAtrament or --atrament-views.
if(TARGET brulion_editor_atrament)
    add_subdirectory(extensionviews/atrament)
    target_link_libraries(brulion PRIVATE brulion_extensionviews_atrament)
    target_compile_definitions(brulion PRIVATE BRULION_HAS_EXTENSION_VIEWS_ATRAMENT)
    qt_target_qml_sources(brulion QML_FILES qml/shell/ExtensionAtramentLines.qml)
    if(BRULION_DEV_QML_ENABLED)
        qt_target_qml_sources(brulion QML_FILES qml/dev/ExtensionAtramentSelfTest.qml)
    endif()
endif()

# Views drawn by Atrament (docs/ATRAMENT.md "The views in Atrament (M3)"; included by
# src/app/CMakeLists.txt in its scope, after the editor's and the planning areas): the
# brulion_views_atrament library — the Tasks view's list (views/atrament/tasksview.h), the Search
# view's results (searchview.h), the AI chat's messages (chattranscript.h) — where the
# block editor drawn by Atrament is built, its rendered spans and icons shared. AtramentView
# (ui/atramentview.cpp, part of the app) shows them as `view: "tasks"` / `"search"`
# (BRULION_HAS_ATRAMENT_VIEWS).
if(TARGET brulion_editor_atrament AND TARGET brulion_planning)
    add_subdirectory(views/atrament)
    target_link_libraries(brulion PRIVATE brulion_views_atrament)
    target_compile_definitions(brulion PRIVATE BRULION_HAS_ATRAMENT_VIEWS)
    # TasksView loads them by file name where they exist (they name AtramentView).
    qt_target_qml_sources(brulion QML_FILES qml/planning/TasksAtramentList.qml qml/content/SearchAtramentList.qml qml/content/SearchAtramentField.qml
        qml/planning/CalendarAgendaAtramentList.qml qml/planning/CalendarMonthAtramentGrid.qml
        qml/planning/CalendarWeekAtramentGrid.qml qml/planning/CalendarDayAtramentPanel.qml
        qml/codefiles/CodeFileAtramentLines.qml qml/shell/SettingsAtramentGroup.qml qml/gitpanel/GitDiffAtramentRows.qml
        qml/views/ChatAtramentList.qml qml/content/AllPagesAtramentList.qml qml/content/TagsAtramentList.qml
        qml/shell/ShellBottomNavAtrament.qml qml/shell/ShellStatusBarAtrament.qml qml/shell/ShellSidebarAtramentTree.qml qml/components/BToastHostAtrament.qml qml/components/BPaletteAtrament.qml qml/planning/GraphAtramentCanvas.qml
        qml/content/ContentPictureAtrament.qml qml/content/ContentPdfAtramentPages.qml
        qml/content/ContentMediaAtramentScreen.qml qml/canvas/CanvasAtramentBoard.qml
        qml/drawing/DrawingAtramentPaper.qml)
    if(BRULION_DEV_QML_ENABLED)
        qt_target_qml_sources(brulion QML_FILES qml/dev/TasksAtramentSelfTest.qml qml/dev/SearchAtramentSelfTest.qml
            qml/dev/AgendaAtramentSelfTest.qml qml/dev/MonthAtramentSelfTest.qml
            qml/dev/WeekAtramentSelfTest.qml qml/dev/CodeFileAtramentSelfTest.qml
            qml/dev/SettingsAtramentSelfTest.qml qml/dev/GitDiffAtramentSelfTest.qml
            qml/dev/SettingsAppearanceAtramentSelfTest.qml qml/dev/SettingsEditorAtramentSelfTest.qml
            qml/dev/SettingsLayoutAtramentSelfTest.qml qml/dev/SettingsNotebookAtramentSelfTest.qml
            qml/dev/SettingsRemindersAtramentSelfTest.qml qml/dev/SettingsAppAtramentSelfTest.qml
            qml/dev/SettingsPrivacyAtramentSelfTest.qml qml/dev/SettingsAutomationAtramentSelfTest.qml
            qml/dev/SettingsBackupsAtramentSelfTest.qml qml/dev/SettingsSyncAtramentSelfTest.qml
            qml/dev/SettingsSearchAtramentSelfTest.qml qml/dev/SettingsShortcutsAtramentSelfTest.qml
            qml/dev/SettingsExtensionsAtramentSelfTest.qml qml/dev/SettingsAiAtramentSelfTest.qml
            qml/dev/ChatAtramentSelfTest.qml qml/dev/AllPagesAtramentSelfTest.qml qml/dev/TagsAtramentSelfTest.qml
            qml/dev/BottomNavAtramentSelfTest.qml qml/dev/StatusBarAtramentSelfTest.qml qml/dev/ToastsAtramentSelfTest.qml qml/dev/SidebarTreeAtramentSelfTest.qml qml/dev/PaletteAtramentSelfTest.qml qml/dev/GraphAtramentSelfTest.qml
            qml/dev/PictureAtramentSelfTest.qml qml/dev/PdfAtramentSelfTest.qml
            qml/dev/MediaAtramentSelfTest.qml qml/dev/CanvasAtramentSelfTest.qml qml/dev/DrawingAtramentSelfTest.qml)
    endif()
endif()

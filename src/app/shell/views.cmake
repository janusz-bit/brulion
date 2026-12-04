# The views shown for routes (docs/UI.md "Navigation"; mapping in qml/shell/ShellRouteView.qml).
# IntroView, OnboardingView and SettingsView belong to the shell; the others are placeholders until the
# views are written. Whoever takes the views over may move this list into their own area
# fragment (src/app/views/area.cmake) — then delete this file and its include in area.cmake
# (a QML file must be registered once).
qt_target_qml_sources(brulion QML_FILES
    qml/views/IntroView.qml
    qml/views/OnboardingView.qml
    qml/views/SettingsView.qml
    qml/views/AllPagesView.qml
    qml/views/CalendarView.qml
    qml/views/CleanupView.qml
    qml/views/ChatView.qml
    qml/views/ChatMessageMenu.qml
    qml/views/ChatActivity.qml
    qml/views/ChatChanges.qml
    qml/views/ChatAgentOptions.qml
    qml/views/ChatQuestionOptions.qml
    qml/views/ChatModelPicker.qml
    qml/views/ChatAgentLimits.qml
    qml/views/AgentUsageButton.qml
    qml/views/AgentUsageDialog.qml
    qml/views/ChatLineageRow.qml
    qml/views/ChatSecretCard.qml
    qml/views/ChatSidePane.qml
    qml/views/ChatComputerList.qml
    qml/views/ChatDrawingViewer.qml
    qml/views/ChatSegment.qml
    qml/views/ChatSegments.qml
    qml/views/ConsoleView.qml
    qml/views/ExtensionRouteView.qml
    qml/views/GraphView.qml
    qml/views/GymView.qml
    qml/views/FlashcardsView.qml
    qml/views/HabitsView.qml
    qml/views/HistoryView.qml
    qml/views/ImportExportView.qml
    qml/views/JournalsView.qml
    qml/views/JournalsJumpDialog.qml
    qml/views/CommentsDialog.qml
    qml/views/NotificationsView.qml
    qml/views/PageView.qml
    qml/views/ReplaceView.qml
    qml/views/SearchView.qml
    qml/views/SyncView.qml
    qml/views/TagsView.qml
    qml/views/TasksView.qml
    qml/views/TrashView.qml
)

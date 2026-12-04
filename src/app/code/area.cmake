# Code mode area of the app (included by src/app/CMakeLists.txt in its scope, so relative paths are
# relative to src/app): projects and AI agents' threads, as in T3 Code (docs/CODE.md). Its model is
# the shell's (shell/codeprojects.h, WorkspaceChats' threads, WorkspaceAgents' sessions in a
# project's folder); here its QML — the view of route "code" and the sidebar AppShell shows in Code
# mode. The Changes panel is the gitpanel area's, the Terminal panel the terminal area's;
# CodeRemoteChanges stands in for it for a project of another computer (its changes from there, its
# git asked there: CodeRemoteGitDialog).
qt_target_qml_sources(brulion
    QML_FILES
        qml/code/CodeView.qml
        qml/code/CodeSidebar.qml
        qml/code/CodeProjectDialog.qml
        qml/code/CodeRemoteChanges.qml
        qml/code/CodeRemoteGitDialog.qml
        qml/code/CodeProjectSection.qml
        qml/code/CodeThreadRow.qml
        qml/code/CodeSnoozeMenu.qml
        qml/code/CodeViewsMenu.qml
        qml/code/CodeScriptsEditor.qml
        qml/code/CodeBranchPicker.qml
        qml/code/CodePullRequestDialog.qml
        qml/code/CodeClonePicker.qml
        qml/code/CodeCloneDialog.qml
        qml/code/CodeCloneRow.qml
        qml/code/CodeSetupBanner.qml
        qml/code/CodeOpenIn.qml
        qml/code/CodeThreadTitle.qml
        qml/code/AgentsDevices.qml
        qml/code/AgentsHeading.qml
        qml/code/AgentsThreadRow.qml
        qml/code/AgentsDeviceRow.qml
        qml/code/AgentsDeviceStartDialog.qml
)

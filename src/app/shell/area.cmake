# The app shell (docs/UI.md: window layout, navigation, onboarding, settings, command palette,
# quick switcher, toasts, shortcuts, tray). Included by src/app/CMakeLists.txt in its scope, so
# relative paths below are relative to src/app.
#
# C++: the static library brulion_shell (QtCore, QtGui, QtNetwork + core modules; unit-tested by
# tests/app/shell without the app): AppController (appshare.cpp: shares from other apps; appautomation.cpp: brulion:// addresses), AppSettings, Workspace (implements the
# editor's EditorHost and QueryHost; workspace*.cpp: index queries, history and trash, folders and
# moves, quick capture — the last three through the core module notebook, shared with brulion-cli —,
# the clipboard's HTML of copied blocks and pasted HTML (core io), PDFs (workspacepdf.cpp: thumbnails,
# "Open in another app", a drawing on a PDF page), reminders — WorkspaceReminders
# over the notifiers of src/app/notify —, sync —
# WorkspaceSync: Nextcloud, a folder of this device (Android's picked folders; DeviceFolderFirstSync
# copies one's notes into a new notebook before it opens), Syncthing, conflicts —, the notebook kept in a GitHub repository —
# WorkspaceGitHub: pull, commit, propose (core github) — and their wiring to the app,
# workspaceintegration), AgentShare ("Share agents with the phone": `brulion-cli acp serve` run while
# the app runs by ServerProcess, a reusable supervisor of brulion-cli servers), HookServer (the
# webhooks of scheduled conversations: `brulion-cli app hooks serve`, the same way), ChatSecrets (a
# secret an AI agent asks for in a private card, handed over as an owner-only file: core secretdrop), CommandModel, ShortcutMap (the commands' custom shortcuts), FolderTreeModel, the sample vault, the tray calendar's
# placement (traypopup.h, pure). SingleInstance is in
# src/ipc (brulion_ipc, desktop). The app registers them as QML types through the QML_FOREIGN wrappers in
# shell/shellqml.h (the src/app/ui pattern; the library's extracted metatypes give qmllint and
# qmlcachegen their full API).
# The desktop (Linux, Windows; BRULION_DESKTOP) only: the system tray (QSystemTrayIcon needs Qt
# Widgets, so main.cpp creates a QApplication there and BRULION_DESKTOP_INTEGRATION is defined for
# it), the QML self-test
# (--selftest-shell, run by ctest as tst_shell_qml), the user journey with screenshots
# (--journey <dir>, shelljourney.h; ctest tst_shell_journey, tests/app/shell/journey.sh) and the
# remote control of the running app for AI agents (--remote-control, remotecontrol.h; ctest
# tst_remote_control_qml), all three on the UI driver (uidriver.h, library brulion_uidriver). The
# remote control and the UI driver are built for Android too (BRULION_APP_CONTROL): no socket
# there, but an AI agent on another computer whose tools reach the app is answered in process.
# QML: qml/Main.qml (listed by src/app/CMakeLists.txt), qml/shell/*, and the views
# (shell/views.cmake).

set(_brulion_shell_dir ${CMAKE_CURRENT_LIST_DIR})

# EditorHost (editor/editorhost.h) is a header-only QObject interface: its moc output must be
# compiled exactly once. The shell's Workspace implements it, so this tiny library provides it
# unless an area included earlier (the editor) already defined the target. Areas that need the
# interface link brulion_editorhost instead of moc-ing the header themselves.
if(NOT TARGET brulion_editorhost)
    qt_add_library(brulion_editorhost STATIC ${CMAKE_CURRENT_SOURCE_DIR}/editor/editorhost.h
        ${CMAKE_CURRENT_SOURCE_DIR}/editor/picturesize.h ${CMAKE_CURRENT_SOURCE_DIR}/editor/picturesize.cpp
        ${CMAKE_CURRENT_SOURCE_DIR}/editor/taskhelpers.h ${CMAKE_CURRENT_SOURCE_DIR}/editor/taskhelpers.cpp)
    target_include_directories(brulion_editorhost PUBLIC ${CMAKE_CURRENT_SOURCE_DIR}/editor)
    target_link_libraries(brulion_editorhost PUBLIC Qt6::Core PRIVATE Qt6::Gui brulion_core_drawing brulion_core_util
        brulion_core_markdown brulion_core_notebook)
    qt_extract_metatypes(brulion_editorhost)
    brulion_set_warnings(brulion_editorhost)
endif()

qt_add_library(brulion_shell STATIC
    ${_brulion_shell_dir}/appcontroller.h ${_brulion_shell_dir}/appcontroller.cpp
    ${_brulion_shell_dir}/appshare.cpp
    ${_brulion_shell_dir}/appautomation.cpp
    ${_brulion_shell_dir}/appsettings.h ${_brulion_shell_dir}/appsettings.cpp
    ${_brulion_shell_dir}/notebookdictionary.h ${_brulion_shell_dir}/notebookdictionary.cpp
    ${_brulion_shell_dir}/applockcontroller.h ${_brulion_shell_dir}/applockcontroller.cpp
    ${_brulion_shell_dir}/appupdates.h ${_brulion_shell_dir}/appupdates.cpp
    ${_brulion_shell_dir}/localai.h ${_brulion_shell_dir}/localai.cpp
    ${_brulion_shell_dir}/mcpserversupervisor.h ${_brulion_shell_dir}/mcpserversupervisor.cpp
    ${_brulion_shell_dir}/semanticsearch.h ${_brulion_shell_dir}/semanticsearch.cpp
    ${_brulion_shell_dir}/webclippersetup.h ${_brulion_shell_dir}/webclippersetup.cpp
    ${_brulion_shell_dir}/commandmodel.h ${_brulion_shell_dir}/commandmodel.cpp
    ${_brulion_shell_dir}/demovault.h ${_brulion_shell_dir}/demovault.cpp
    ${_brulion_shell_dir}/devicefolderfirstsync.h ${_brulion_shell_dir}/devicefolderfirstsync.cpp
    ${_brulion_shell_dir}/folderchoices.h ${_brulion_shell_dir}/folderchoices.cpp
    ${_brulion_shell_dir}/foldertreemodel.h ${_brulion_shell_dir}/foldertreemodel.cpp
    ${_brulion_shell_dir}/indexworkers.h
    ${_brulion_shell_dir}/navigation.h ${_brulion_shell_dir}/navigation.cpp
    ${_brulion_shell_dir}/recentnotebooks.h ${_brulion_shell_dir}/recentnotebooks.cpp
    ${_brulion_shell_dir}/tabs.h ${_brulion_shell_dir}/tabs.cpp
    ${_brulion_shell_dir}/replacesession.h ${_brulion_shell_dir}/replacesession.cpp
    ${_brulion_shell_dir}/shortcutmap.h ${_brulion_shell_dir}/shortcutmap.cpp
    ${_brulion_shell_dir}/traypopup.h ${_brulion_shell_dir}/traypopup.cpp
    ${_brulion_shell_dir}/viewkeeper.h ${_brulion_shell_dir}/viewkeeper.cpp
    ${_brulion_shell_dir}/viewtraits.h ${_brulion_shell_dir}/viewtraits.cpp
    ${_brulion_shell_dir}/workspace.h ${_brulion_shell_dir}/workspace.cpp
    ${_brulion_shell_dir}/workspacequery.cpp
    ${_brulion_shell_dir}/workspacehistory.cpp
    ${_brulion_shell_dir}/workspacefolders.cpp
    ${_brulion_shell_dir}/workspaceclipboard.cpp
    ${_brulion_shell_dir}/workspacepictures.cpp
    ${_brulion_shell_dir}/workspacepdf.cpp
    ${_brulion_shell_dir}/workspaceflashcards.cpp
    ${_brulion_shell_dir}/workspacereminders.h ${_brulion_shell_dir}/workspacereminders.cpp
    ${_brulion_shell_dir}/workspacebackups.h ${_brulion_shell_dir}/workspacebackups.cpp
    ${_brulion_shell_dir}/workspaceextensions.h ${_brulion_shell_dir}/workspaceextensions.cpp
    ${_brulion_shell_dir}/workspacemacros.cpp
    ${_brulion_shell_dir}/workspaceapp.cpp
    ${_brulion_shell_dir}/appscripting.h ${_brulion_shell_dir}/appscripting.cpp
    ${_brulion_shell_dir}/themepages.h ${_brulion_shell_dir}/themepages.cpp
    ${_brulion_shell_dir}/workspacechats.h ${_brulion_shell_dir}/workspacechats.cpp ${_brulion_shell_dir}/chattitles.cpp
    ${_brulion_shell_dir}/workspacecamera.h ${_brulion_shell_dir}/workspacecamera.cpp
    ${_brulion_shell_dir}/chatlineage.h ${_brulion_shell_dir}/chatlineage.cpp
    ${_brulion_shell_dir}/chatschedules.h ${_brulion_shell_dir}/chatschedules.cpp
    ${_brulion_shell_dir}/chatsecrets.h ${_brulion_shell_dir}/chatsecrets.cpp
    ${_brulion_shell_dir}/hookserver.h ${_brulion_shell_dir}/hookserver.cpp
    ${_brulion_shell_dir}/chatcontrol.h ${_brulion_shell_dir}/chatcontrol.cpp
    ${_brulion_shell_dir}/notificationcenter.h ${_brulion_shell_dir}/notificationcenter.cpp
    ${_brulion_shell_dir}/codeprojects.h ${_brulion_shell_dir}/codeprojects.cpp
    ${_brulion_shell_dir}/remoteprojects.h ${_brulion_shell_dir}/remoteprojects.cpp
    ${_brulion_shell_dir}/computerchats.h ${_brulion_shell_dir}/computerchats.cpp
    ${_brulion_shell_dir}/devicethreads.h ${_brulion_shell_dir}/devicethreads.cpp
    ${_brulion_shell_dir}/devicedirectory.h ${_brulion_shell_dir}/devicedirectory.cpp
    ${_brulion_shell_dir}/devicepublisher.h ${_brulion_shell_dir}/devicepublisher.cpp
    ${_brulion_shell_dir}/deviceaccess.h ${_brulion_shell_dir}/deviceaccess.cpp
    ${_brulion_shell_dir}/codeconfig.cpp ${_brulion_shell_dir}/codeworktrees.cpp ${_brulion_shell_dir}/codeeditors.cpp
    ${_brulion_shell_dir}/codeclones.cpp
    ${_brulion_shell_dir}/codethreads.h ${_brulion_shell_dir}/codethreads.cpp
    ${_brulion_shell_dir}/codescriptsmodel.h ${_brulion_shell_dir}/codescriptsmodel.cpp
    ${_brulion_shell_dir}/workspaceagents.h ${_brulion_shell_dir}/workspaceagents.cpp
    ${_brulion_shell_dir}/chattools.h ${_brulion_shell_dir}/chattools.cpp
    ${_brulion_shell_dir}/agentshare.h ${_brulion_shell_dir}/agentshare.cpp
    ${_brulion_shell_dir}/agentlimits.h ${_brulion_shell_dir}/agentlimits.cpp
    ${_brulion_shell_dir}/agentusage.h ${_brulion_shell_dir}/agentusage.cpp
    ${_brulion_shell_dir}/serverprocess.h ${_brulion_shell_dir}/serverprocess.cpp
    ${_brulion_shell_dir}/writingsession.h ${_brulion_shell_dir}/writingsession.cpp
    ${_brulion_shell_dir}/aiask.h ${_brulion_shell_dir}/aiask.cpp
    ${_brulion_shell_dir}/aireportdraft.h ${_brulion_shell_dir}/aireportdraft.cpp
    ${_brulion_shell_dir}/workspaceencryption.h ${_brulion_shell_dir}/workspaceencryption.cpp
    ${_brulion_shell_dir}/encryptedpagehost.h ${_brulion_shell_dir}/encryptedpagehost.cpp
    ${_brulion_shell_dir}/extensionviewmodel.h ${_brulion_shell_dir}/extensionviewmodel.cpp
    ${_brulion_shell_dir}/extensionmodels.h ${_brulion_shell_dir}/extensionmodels.cpp
    ${_brulion_shell_dir}/workspacesync.h ${_brulion_shell_dir}/workspacesync.cpp
    ${_brulion_shell_dir}/workspacesyncruns.cpp
    ${_brulion_shell_dir}/workspacesyncencryption.cpp
    ${_brulion_shell_dir}/workspacegithub.h ${_brulion_shell_dir}/workspacegithub.cpp
    ${_brulion_shell_dir}/workspacegit.h ${_brulion_shell_dir}/workspacegit.cpp
    ${_brulion_shell_dir}/workspacecomments.h ${_brulion_shell_dir}/workspacecomments.cpp
    ${_brulion_shell_dir}/workspacecalendars.h ${_brulion_shell_dir}/workspacecalendars.cpp
    ${_brulion_shell_dir}/workspaceintegration.h ${_brulion_shell_dir}/workspaceintegration.cpp
    # The views' C++ (qml/views/*.qml)
    ${_brulion_shell_dir}/cleanupselection.h ${_brulion_shell_dir}/cleanupselection.cpp
)
# The documentation (guide/<language>/*.md, Brulion notes about Brulion: en English, pl Polish, de German) as
# :/guide/<language>/<name>.md; demovault.cpp (updateDocsVault) writes one language's pages at the
# root of the separate notebook "Brulion Documentation" (notebook::docsNotebookFolder()) and keeps
# them up to date.
file(GLOB_RECURSE _brulion_guide_files CONFIGURE_DEPENDS ${_brulion_shell_dir}/guide/*.md)
qt_add_resources(brulion_shell brulion_guide
    PREFIX /guide
    BASE ${_brulion_shell_dir}/guide
    FILES ${_brulion_guide_files})
# Resources become sources of the target: lupdate (update_translations) would parse the pages as
# C++ and warn about their brackets.
set_property(TARGET brulion_shell APPEND PROPERTY QT_EXCLUDE_SOURCES_FROM_TRANSLATION ${_brulion_guide_files})
target_include_directories(brulion_shell PUBLIC ${_brulion_shell_dir})
target_link_libraries(brulion_shell
    PUBLIC Qt6::Core Qt6::Gui Qt6::Qml brulion_editorhost brulion_core_vault brulion_core_index brulion_core_markdown
           brulion_core_reminders brulion_core_dates brulion_core_log brulion_core_notebook brulion_core_backup
           brulion_core_extensions brulion_core_ai brulion_core_acp brulion_core_agentlimits brulion_core_agentusage brulion_core_chat brulion_core_codethreads brulion_core_schedule brulion_core_webhook brulion_core_secretdrop brulion_core_automation brulion_planning
           brulion_core_writing
           brulion_core_encryption brulion_core_applock brulion_core_semantic
    PRIVATE Qt6::Network brulion_core_aireport brulion_core_tailscale brulion_core_appupdate brulion_core_util brulion_core_text brulion_core_sync brulion_core_io brulion_core_webpicture
            brulion_core_github brulion_core_caldav brulion_core_clipper brulion_core_gitcli brulion_core_comments brulion_core_codeai brulion_core_uilayout
            brulion_core_drawing brulion_core_attachments brulion_core_fsrsfit brulion_core_pdfoutline brulion_notify brulion_background
            brulion_ui_helpers # folderchoices.cpp: TextHelper's fuzzy ranking
            brulion_ui_memory # viewkeeper.cpp: MemoryPolicy's letGo()
            brulion_ui_scale) # appsettings.cpp, appcontroller.cpp: the interface scale
# Autostart ("Start when you sign in", Windows); AndroidBridge (permissions, test notification);
# WasmStorage + WasmNotifier; PDFs (workspacepdf.cpp: the thumbnails' cache of brulion_pdfview,
# src/app/pdf — its area is included before this one — and openexternal.h).
target_link_libraries(brulion_shell PRIVATE brulion_platform brulion_pdfview)
# A thread's @-mentioned files go to its agent as links (workspaceagents.cpp; core codefiles).
target_link_libraries(brulion_shell PRIVATE brulion_core_codefiles)
# Speech recognition and the recorder's clock (AppController.speech: src/app/media — its area is
# included before this one); the slash commands this build cannot run (the editor's blocktext.h).
target_link_libraries(brulion_shell PUBLIC brulion_media PRIVATE brulion_editor)
# The text of PDFs and pictures for the search (src/app/attachments — its area is included before this
# one): Workspace.attachments, its type in workspace.h.
target_link_libraries(brulion_shell PUBLIC brulion_attachments)
# The editor's photos and scans (Workspace.camera, workspacecamera.h): a scan's folder
# (src/app/scan — its area is included before this one).
target_link_libraries(brulion_shell PRIVATE brulion_scan)
target_compile_definitions(brulion_shell PRIVATE BRULION_VERSION="${PROJECT_VERSION}"
    BRULION_UPDATE_CHECK=$<BOOL:${BRULION_UPDATE_CHECK}>)
# Where "Report response" sends a report of an AI answer (aireportdraft.h): the email address of
# the top CMakeLists.txt's BRULION_AI_REPORT_EMAIL, "" a new issue on GitHub.
set_property(SOURCE ${_brulion_shell_dir}/aireportdraft.cpp APPEND PROPERTY COMPILE_DEFINITIONS
    "BRULION_AI_REPORT_EMAIL=\"${BRULION_AI_REPORT_EMAIL}\"")
# The model on the device (localai.h): where the app looks for the model runner's plugin — next
# to llama.cpp's libraries in <lib>/brulion of the installed app, and in a debug build also where
# they were built (the app run from its build folder). A build without it defines nothing here.
if(BRULION_LOCAL_AI_ENABLED)
    # From the program's folder to <lib>/brulion, whatever the install folders are (relative to
    # the prefix, or absolute as Nix gives them).
    include(GNUInstallDirs)
    file(RELATIVE_PATH _brulion_localai_dir "${CMAKE_INSTALL_FULL_BINDIR}" "${CMAKE_INSTALL_FULL_LIBDIR}/brulion")
    target_compile_definitions(brulion_shell PRIVATE BRULION_LOCAL_AI
        BRULION_LOCALAI_RELATIVE_DIR="${_brulion_localai_dir}")
    if(CMAKE_BUILD_TYPE STREQUAL "Debug")
        # On the one source that reads it: an absolute path on all of them would keep ccache from
        # sharing their compiles between checkouts (cmake/BrulionCcache.cmake).
        set_property(SOURCE ${_brulion_shell_dir}/appcontroller.cpp TARGET_DIRECTORY brulion_shell APPEND
            PROPERTY COMPILE_DEFINITIONS BRULION_LOCALAI_BUILD_DIR="${BRULION_LOCAL_AI_OUTPUT_DIR}")
    endif()
endif()
qt_extract_metatypes(brulion_shell)
brulion_set_warnings(brulion_shell)

# --- The app: QML registration, desktop integration, QML files ------------------------------
target_sources(brulion PRIVATE shell/shellqml.h)
# The generated QML type registration includes the shell headers by file name.
target_include_directories(brulion PRIVATE ${_brulion_shell_dir})
target_link_libraries(brulion PRIVATE brulion_shell)

if(BRULION_DESKTOP OR ANDROID)
    # The UI driver (uidriver.h): real input and item finding for the self-test, the journey and
    # the remote control (tests/app/shell: tst_uidriver).
    qt_add_library(brulion_uidriver STATIC ${_brulion_shell_dir}/uidriver.h ${_brulion_shell_dir}/uidriver.cpp)
    target_include_directories(brulion_uidriver PUBLIC ${_brulion_shell_dir})
    target_link_libraries(brulion_uidriver PUBLIC Qt6::Core Qt6::Gui Qt6::Quick PRIVATE brulion_ui_qmlcall)
    brulion_set_warnings(brulion_uidriver)
    # The remote control (remotecontrol.h): the desktop's socket, and in process for an AI agent on
    # another computer — on Android only so (no socket there).
    target_sources(brulion PRIVATE shell/remotecontrol.h shell/remotecontrol.cpp)
    target_link_libraries(brulion PRIVATE brulion_ipc brulion_uidriver)
    target_compile_definitions(brulion PRIVATE BRULION_APP_CONTROL=1)
endif()
if(BRULION_DESKTOP)
    find_package(Qt6 REQUIRED COMPONENTS Widgets)
    target_sources(brulion PRIVATE shell/desktop/desktoptray.h shell/desktop/desktoptray.cpp
        shell/shellselftest.h shell/shellselftest.cpp shell/shelljourney.h shell/shelljourney.cpp
        shell/onboardingselftest.h shell/onboardingselftest.cpp shell/chatselftest.h shell/chatselftest.cpp)
    # One Brulion per session, the messages of brulion-cli and the remote control's socket
    # (src/ipc); `brulion cli …` runs the command line (src/cli) inside the app's binary (the
    # AppImage's one entry point).
    target_link_libraries(brulion PRIVATE Qt6::Widgets brulion_ipc brulion_cli brulion_uidriver)
    target_compile_definitions(brulion PRIVATE BRULION_DESKTOP_INTEGRATION=1)
endif()

qt_target_qml_sources(brulion QML_FILES
    qml/shell/AppShell.qml
    qml/shell/ShellAboutDialog.qml
    qml/shell/ShellAiReportDialog.qml
    qml/shell/ShellAutomationDialog.qml
    qml/shell/ShellDeleteDialog.qml
    qml/shell/ShellDrawerFoot.qml
    qml/shell/ShellDrawerPlaces.qml
    qml/shell/ShellAutomationSettings.qml
    qml/shell/ShellBackupSettings.qml
    qml/shell/ShellBottomNav.qml
    qml/shell/ShellChatSchedules.qml
    qml/shell/ShellContextDrawer.qml
    qml/shell/ShellContributionItems.qml
    qml/shell/ShellExtensionApproval.qml
    qml/shell/ShellExtensionCopy.qml
    qml/shell/ShellExtensionQuestion.qml
    qml/shell/ShellExtensionSettingRow.qml
    qml/shell/ShellExtensionSettings.qml
    qml/shell/ShellExtensionView.qml
    qml/shell/ShellLiveIndicator.qml
    qml/shell/ShellLockScreen.qml
    qml/shell/ShellMacroDialog.qml
    qml/shell/ShellMoveDialog.qml
    qml/shell/ShellMoveWords.qml
    qml/shell/ShellNewPageDialog.qml
    qml/shell/ShellNotebookMenu.qml
    qml/shell/ShellPageWindow.qml
    qml/shell/ShellPrivacySettings.qml
    qml/shell/ShellQuickCapture.qml
    qml/shell/ShellRail.qml
    qml/shell/ShellRenameDialog.qml
    qml/shell/ShellTimerBanner.qml
    qml/shell/ShellRouteTitles.qml
    qml/shell/ShellRouteView.qml
    qml/shell/ShellSemanticSettings.qml
    qml/shell/ShellSettingDividers.qml
    qml/shell/ShellSettingRow.qml
    qml/shell/SettingsAtramentSlot.qml
    qml/shell/ShellShareActions.qml
    qml/shell/ShellShareDialog.qml
    qml/shell/ShellShortcutSettings.qml
    qml/shell/ShellShortcutsDialog.qml
    qml/shell/ShellSidePanel.qml
    qml/shell/ShellSidebar.qml
    qml/shell/ShellSplash.qml
    qml/shell/ShellStatusBar.qml
    qml/shell/ShellSyncFooter.qml
    qml/shell/ShellTabBar.qml
    qml/shell/ShellTabPane.qml
    qml/shell/ShellThemePages.qml
    qml/shell/ShellTopBar.qml
    qml/shell/ShellTrayCalendar.qml
    qml/shell/ShellUpdateBanner.qml
)

include(${_brulion_shell_dir}/views.cmake)

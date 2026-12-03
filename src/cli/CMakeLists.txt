# brulion-cli — the command line for scripts and AI agents (docs/CLI.md): headless commands over a
# notebook folder with JSON output, an MCP server (`brulion-cli mcp`), and the `app …` commands for
# the running app (`app open`; with its remote control on, state, input and screenshots). Desktop
# only (added by the top-level CMakeLists.txt outside Android and the browser). One command
# registry (registry.cpp) gives the argument parser, the help, the JSON Schema and the MCP tools.
# Built on the core module notebook (the app's own logic), never on the app's shell: no reminders,
# no settings written, and no sync but that of `acp serve --nextcloud` (hostsync.cpp: the agents'
# copy of a notebook, kept with the app's sync engine).
#
# brulion_cli: the static library (the app links it for `brulion cli …`, tests/cli for in-process
# checks); brulion-cli: the executable.
qt_add_library(brulion_cli STATIC
    cli.h cli_p.h commands_p.h mcp_p.h
    acpagent.h acpagent.cpp
    acphost.h acphost.cpp
    acpterminals.h acpterminals.cpp
    acpdevices.h acpdevices.cpp
    acpusage.cpp
    acptrust.h acptrust.cpp
    args.cpp
    authserver.h authserver.cpp
    clip_p.h
    clipinstall.cpp
    cliphost.cpp
    commands_app.cpp
    commands_calendar.cpp
    commands_common.cpp
    commands_extensions.cpp
    commands_clip.cpp
    commands_habits.cpp
    commands_comments.cpp
    commands_gym.cpp
    commands_import.cpp
    commands_cards.cpp
    commands_index.cpp
    commands_journal.cpp
    commands_meta.cpp
    commands_pages.cpp
    commands_publish.cpp
    commands_tasks.cpp
    commands_tools.cpp
    commands_uri.cpp
    context.cpp
    hooks.cpp
    hostsync.h hostsync.cpp
    http.h http.cpp
    mcp.cpp
    mcpremote.h mcpremote.cpp
    oauth.h oauth.cpp
    output.cpp
    registry.cpp
    run.cpp
)
target_include_directories(brulion_cli PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
# Public: the internal header cli_p.h (tests/cli) includes core headers.
target_link_libraries(brulion_cli
    PUBLIC Qt6::Core brulion_core_notebook brulion_core_calc brulion_core_reminders brulion_core_index
           brulion_core_markdown brulion_core_dates brulion_core_vault brulion_core_text brulion_core_util
           brulion_core_extensions brulion_core_comments
    PRIVATE brulion_core_acp brulion_core_gitcli brulion_core_agentusage brulion_core_ai brulion_core_chat brulion_core_tailscale brulion_core_qr brulion_core_attachments brulion_core_sync brulion_core_automation brulion_core_clipper brulion_core_publish brulion_core_caldav brulion_core_fsrsfit
            brulion_core_io brulion_core_cloudimport brulion_core_semantic brulion_core_speech brulion_core_webhook brulion_ipc brulion_pty Qt6::Network)
target_compile_definitions(brulion_cli PRIVATE BRULION_VERSION="${PROJECT_VERSION}")
# `search --semantic` (commands_index.cpp) and `version --plugins` (commands_meta.cpp): the plugins
# over llama.cpp where the app has them — <lib>/brulion from the program's folder (Windows: next
# to it), and in a debug build also where they were built (src/app/shell/area.cmake does the same
# for the app). A build without them defines nothing.
if(BRULION_LOCAL_AI_ENABLED)
    include(GNUInstallDirs)
    file(RELATIVE_PATH _brulion_cli_localai_dir "${CMAKE_INSTALL_FULL_BINDIR}" "${CMAKE_INSTALL_FULL_LIBDIR}/brulion")
    target_compile_definitions(brulion_cli PRIVATE BRULION_LOCAL_AI
        BRULION_LOCALAI_RELATIVE_DIR="${_brulion_cli_localai_dir}")
    if(CMAKE_BUILD_TYPE STREQUAL "Debug")
        # On the one source that reads it (cmake/BrulionCcache.cmake: no absolute path on them all).
        set_property(SOURCE commands_common.cpp APPEND
            PROPERTY COMPILE_DEFINITIONS BRULION_LOCALAI_BUILD_DIR="${BRULION_LOCAL_AI_OUTPUT_DIR}")
    endif()
endif()
brulion_set_warnings(brulion_cli)

qt_add_executable(brulion-cli main.cpp)
brulion_windows_resources(brulion-cli "Brulion command line")
target_link_libraries(brulion-cli PRIVATE brulion_cli)
brulion_set_warnings(brulion-cli)

# Messages for people in the system's language (docs/CLI.md "Language"; run.cpp picks it): the
# app's catalogues i18n/brulion_pl.ts and brulion_en.ts, whose lupdate (src/app, the target
# update_translations) collects this library's tr() texts too, so the core's messages the CLI
# passes on (queries, the vault) are translated as well. The app's binary carries the .qm files for
# `brulion cli …`; brulion-cli gets its own copy as :/i18n/brulion_<lang>.qm. A CLI-only build
# (BRULION_BUILD_APP=OFF) without Qt's LinguistTools stays English.
if(COMMAND qt_add_lrelease)
    qt_add_lrelease(
        TS_FILES ${PROJECT_SOURCE_DIR}/i18n/brulion_pl.ts ${PROJECT_SOURCE_DIR}/i18n/brulion_de.ts
                 ${PROJECT_SOURCE_DIR}/i18n/brulion_en.ts
        LRELEASE_TARGET brulion_cli_lrelease
        QM_FILES_OUTPUT_VARIABLE brulion_cli_qm_files)
    qt_add_resources(brulion-cli brulion_cli_translations
        PREFIX /i18n
        BASE ${CMAKE_CURRENT_BINARY_DIR}
        FILES ${brulion_cli_qm_files}
        OPTIONS --no-compress) # (read in place, not unpacked: src/app/CMakeLists.txt)
else()
    message(STATUS "brulion-cli: no Qt LinguistTools, its messages stay English")
endif()

include(GNUInstallDirs)
install(TARGETS brulion-cli RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})
# The agent skill (agentskills format) for Claude Code, Hermes and other agents.
install(FILES ${PROJECT_SOURCE_DIR}/packaging/agent/brulion/SKILL.md
    DESTINATION ${CMAKE_INSTALL_DATADIR}/brulion/agent-skills/brulion)

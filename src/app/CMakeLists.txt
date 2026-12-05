qt_add_executable(brulion WIN32 MACOSX_BUNDLE
    main.cpp
)

# Developer QML: the component gallery (`--gallery`), the editor playground (`--editor`) and the
# in-app scripts and self-tests (`--editor-script`: qml/dev/PageScript.qml,
# qml/content/ContentJournalsSelfTest.qml), about 0.7 MB of compiled QML. Left out of the
# Android and browser builds that are shipped (Release, MinSizeRel), where these options then
# load nothing (PageView and JournalsView load them from their files, only when asked). Desktop builds and
# the other build types have them (the ctest QML self-tests need them).
# BRULION_DEV_QML=AUTO (the default) decides by platform and CMAKE_BUILD_TYPE on every configure,
# so a build dir reused for another build type follows it; ON or OFF force it. The result is
# BRULION_DEV_QML_ENABLED (also read by tests/app).
set(BRULION_DEV_QML AUTO CACHE STRING
    "Build the developer QML (gallery, editor playground, in-app self-tests): AUTO, ON or OFF")
set_property(CACHE BRULION_DEV_QML PROPERTY STRINGS AUTO ON OFF)
string(TOUPPER "${BRULION_DEV_QML}" _brulion_dev_qml)
if(_brulion_dev_qml STREQUAL "AUTO")
    if((ANDROID OR EMSCRIPTEN) AND CMAKE_BUILD_TYPE MATCHES "^(Release|MinSizeRel)$")
        set(_brulion_dev_qml OFF)
    else()
        set(_brulion_dev_qml ON)
    endif()
elseif(_brulion_dev_qml MATCHES "^(ON|YES|TRUE|Y|1)$")
    set(_brulion_dev_qml ON)
elseif(_brulion_dev_qml MATCHES "^(OFF|NO|FALSE|N|0)$")
    set(_brulion_dev_qml OFF)
else()
    message(FATAL_ERROR "BRULION_DEV_QML must be AUTO, ON or OFF, not '${BRULION_DEV_QML}'")
endif()
set(BRULION_DEV_QML_ENABLED ${_brulion_dev_qml} CACHE INTERNAL "Effective BRULION_DEV_QML")
message(STATUS "Developer QML: ${BRULION_DEV_QML_ENABLED} (BRULION_DEV_QML=${BRULION_DEV_QML})")

# --- Design system (docs/UI.md): Theme singleton, shared B* components, the dev gallery and
# their C++ helpers (QML singletons DatesHelper, TextHelper, DiffHelper, KeyboardInsets,
# DeviceInfo, DevTools).
set(BRULION_UI_QML
    qml/theme/Theme.qml
    qml/components/BAccentDialog.qml
    qml/components/BAvatar.qml
    qml/components/BBadge.qml
    qml/components/BBreadcrumb.qml
    qml/components/BButton.qml
    qml/components/BCard.qml
    qml/components/BCheckBox.qml
    qml/components/BChip.qml
    qml/components/BColorSwatch.qml
    qml/components/BCommandPalette.qml
    qml/components/BConfirmDialog.qml
    qml/components/BDatePicker.qml
    qml/components/BDialog.qml
    qml/components/BDiffView.qml
    qml/components/BEmptyState.qml
    qml/components/BFocusRingShape.qml
    qml/components/BFontPickerDialog.qml
    qml/components/BIconButton.qml
    qml/components/BKbd.qml
    qml/components/BKeyboardFocusKeeper.qml
    qml/components/BKeyboardPlaceholder.qml
    qml/components/BLinkPreview.qml
    qml/components/BLinkTargets.qml
    qml/components/BListItem.qml
    qml/components/BMenu.qml
    qml/components/BMenuItem.qml
    qml/components/BMenuSeparator.qml
    qml/components/BMergeView.qml
    qml/components/BPageIcon.qml
    qml/components/BPalette.qml
    qml/components/BProgressBar.qml
    qml/components/BQuickSwitcher.qml
    qml/components/BReminderDialog.qml
    qml/components/BRichText.qml
    qml/components/BRowScrollBar.qml
    qml/components/BListScrollState.qml
    qml/components/BScrollBar.qml
    qml/components/BSearchField.qml
    qml/components/BSectionHeader.qml
    qml/components/BSegmented.qml
    qml/components/BShadow.qml
    qml/components/BSpinner.qml
    qml/components/BSplitHandle.qml
    qml/components/BSuggestField.qml
    qml/components/BSlider.qml
    qml/components/BSwitch.qml
    qml/components/BTabBar.qml
    qml/components/BTabButton.qml
    qml/components/BText.qml
    qml/components/BTextArea.qml
    qml/components/BTextField.qml
    qml/components/BThemeCards.qml
    qml/components/BThemePreview.qml
    qml/components/BTimePicker.qml
    qml/components/BTimePickerDialog.qml
    qml/components/BTintShapes.qml
    qml/components/BToast.qml
    qml/components/BToastHost.qml
    qml/components/BToolTip.qml
    qml/components/LinkPreviews.qml
    qml/components/OpenIn.qml
)
if(BRULION_DEV_QML_ENABLED)
    list(APPEND BRULION_UI_QML qml/dev/Gallery.qml qml/dev/GallerySection.qml)
    # Atrament inside the app (`--atrament`, docs/ATRAMENT.md), where Atrament is built.
    if(TARGET brulion_atrament_gallery)
        list(APPEND BRULION_UI_QML qml/dev/AtramentDemo.qml)
    endif()
endif()
# DatesHelper, TextHelper and DiffHelper live in the GUI-free static library brulion_ui_helpers
# (src/app/ui/CMakeLists.txt, unit-tested in tests/app) and are registered here by
# ui/qmlforeign.h; DevTools and DeviceInfo are app-only.
# Qt6::GuiPrivate (FilePicker's QPA dialog helper, brulion_ui_files) also known in this directory:
# the app's deferred finalizer walks the links of brulion_ui_files here ("GuiPrivate … not declared").
set(QT_NO_PRIVATE_MODULE_WARNING ON)
find_package(Qt6 REQUIRED COMPONENTS GuiPrivate)
add_subdirectory(ui)
# The scroll probe (ui/scrollprobe.h, `--scroll-probe`): a measuring tool for developers, ~160 KB
# of code, nothing at run time unless asked for. Left out of the Android and browser builds that
# are shipped (Release, MinSizeRel; then `--scroll-probe` only says so); measurement builds
# (RelWithDebInfo — a debuggable APK — or Debug) and desktop builds have it (ctest
# tst_scroll_jumps_qml needs it).
if((ANDROID OR EMSCRIPTEN) AND CMAKE_BUILD_TYPE MATCHES "^(Release|MinSizeRel)$")
    set(_brulion_scroll_probe_default OFF)
else()
    set(_brulion_scroll_probe_default ON)
endif()
option(BRULION_SCROLL_PROBE "Build the scroll probe (--scroll-probe)" ${_brulion_scroll_probe_default})
if(BRULION_SCROLL_PROBE)
    set(_brulion_scroll_probe_sources ui/scrollprobe.cpp)
else()
    set(_brulion_scroll_probe_sources ui/scrollprobe_off.cpp)
endif()
set(BRULION_UI_SOURCES
    ui/qmlforeign.h
    ui/devtools.h ui/devtools.cpp
    ui/devtesting.h ui/devtesting.cpp
    ui/scrollprobe.h ${_brulion_scroll_probe_sources}
    ui/deviceinfo.h ui/deviceinfo.cpp
    ui/focusring.h ui/focusring.cpp
    ui/keyboardsources.h ui/keyboardsources.cpp
)
# AtramentView (`AtramentView { view: "gallery" }`): an Atrament view in QML (docs/ATRAMENT.md D12).
if(TARGET brulion_atrament_gallery)
    list(APPEND BRULION_UI_SOURCES ui/atramentview.h ui/atramentview.cpp ui/atramentviews.cpp
         ui/atramentmedia.h ui/atramentmedia.cpp)
endif()
set_source_files_properties(qml/theme/Theme.qml qml/components/LinkPreviews.qml qml/components/OpenIn.qml
    PROPERTIES QT_QML_SINGLETON_TYPE TRUE)
# The generated QML type registration includes the helper headers by file name.
target_include_directories(brulion PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/ui)
target_link_libraries(brulion PRIVATE brulion_ui_helpers brulion_ui_touch brulion_ui_smoothscroll brulion_ui_scroll brulion_ui_icons brulion_ui_network brulion_ui_fonts
    brulion_ui_files brulion_ui_layoutdump brulion_ui_scale brulion_ui_shutdown brulion_ui_memory brulion_ui_memory_quick
    brulion_ui_qmlcall brulion_ui_viewport)
# Lucide icons (assets/icons, ISC licence) as :/icons/<name>.svg, used by BIcon (through
# image://bicon/…, ui/iconprovider.h); the logo as
# :/images/logo.svg.
file(GLOB _brulion_icons CONFIGURE_DEPENDS ${PROJECT_SOURCE_DIR}/assets/icons/*.svg)
qt_add_resources(brulion brulion_icons
    PREFIX /icons
    BASE ${PROJECT_SOURCE_DIR}/assets/icons
    FILES ${_brulion_icons})
qt_add_resources(brulion brulion_logo
    PREFIX /images
    BASE ${PROJECT_SOURCE_DIR}/assets
    FILES ${PROJECT_SOURCE_DIR}/assets/logo.svg)

# main.cpp removes QQmlApplicationEngine's QML file selector (startup time): file selector
# directories (+android/, +wasm/ …) among the app's QML and resources would be ignored.
file(GLOB_RECURSE _brulion_file_selectors LIST_DIRECTORIES true
    ${CMAKE_CURRENT_SOURCE_DIR}/* ${PROJECT_SOURCE_DIR}/assets/*)
list(FILTER _brulion_file_selectors INCLUDE REGEX "/\\+[^/]*$")
if(_brulion_file_selectors)
    message(FATAL_ERROR "QML file selectors are not used (src/app/main.cpp): ${_brulion_file_selectors}")
endif()

# No QML imports QtQuick.Dialogs or the run-time style selector QtQuick.Controls: the deploy tools
# (androiddeployqt, windeployqt, linuxdeploy, the browser build's static plugin list) follow every
# import qmlimportscanner reports — QtQuick.Controls' optional imports of all five other styles,
# QtQuick.Dialogs' fallback dialog per style —, about 15 MB of an APK (docs/PERFORMANCE.md L9).
# Pickers: FilePicker (src/app/ui/filepicker.h); controls: QtQuick.Templates as T or
# QtQuick.Controls.Basic (main.cpp also selects Basic).
file(GLOB_RECURSE _brulion_qml_sources CONFIGURE_DEPENDS ${CMAKE_CURRENT_SOURCE_DIR}/qml/*.qml)
set(_brulion_bad_qml_imports "")
foreach(_qml IN LISTS _brulion_qml_sources)
    file(STRINGS ${_qml} _bad REGEX "^[ \t]*import[ \t]+QtQuick\\.(Dialogs|Controls)([ \t]+[0-9.]+)?([ \t]+as[ \t]+[A-Za-z_]+)?[ \t]*;?[ \t]*$")
    if(_bad)
        file(RELATIVE_PATH _rel ${CMAKE_CURRENT_SOURCE_DIR} ${_qml})
        list(APPEND _brulion_bad_qml_imports "${_rel}")
    endif()
endforeach()
if(_brulion_bad_qml_imports)
    list(JOIN _brulion_bad_qml_imports ", " _bad_list)
    message(FATAL_ERROR "QML must not import QtQuick.Dialogs or QtQuick.Controls (the run-time style "
        "selection deploys every style: docs/PERFORMANCE.md L9); use FilePicker and QtQuick.Controls.Basic "
        "or QtQuick.Templates as T: ${_bad_list}")
endif()

# Android and browser builds that are shipped (Release, MinSizeRel) carry their own Qt, so the
# compiled QML always matches it and the QML source text in the resources is never read: leave it
# out (DISCARD_QML_CONTENTS: the files stay, empty; ~1 MB). Elsewhere Qt can be the system's: a Qt
# update makes the compiled units stale and the engine falls back to the source.
set(_brulion_discard_qml)
if((ANDROID OR EMSCRIPTEN) AND CMAKE_BUILD_TYPE MATCHES "^(Release|MinSizeRel)$")
    set(_brulion_discard_qml DISCARD_QML_CONTENTS)
endif()
qt_add_qml_module(brulion
    URI Brulion
    VERSION 1.0
    ${_brulion_discard_qml}
    QML_FILES
        qml/Main.qml
        ${BRULION_UI_QML}
    SOURCES
        ${BRULION_UI_SOURCES}
    RESOURCES
        ../../assets/logo.svg
)

set_target_properties(brulion PROPERTIES OUTPUT_NAME brulion)
# Windows: the icon and version information of brulion.exe.
brulion_windows_resources(brulion "Brulion")

# --- App areas (editor, shell, views, ...): every src/app/<area>/area.cmake is included here.
# An area adds its C++ with target_sources(brulion PRIVATE <area>/x.cpp ...) and its QML with
# qt_target_qml_sources(brulion QML_FILES qml/<area>/X.qml ...) (paths relative to src/app),
# so parallel work never edits this file. C++ types use QML_ELEMENT/QML_SINGLETON.
# Every QML file is compiled to C++ (docs/UI.md "Compiled QML"; ctest tst_qml_compiled reads the
# statistics): qt_target_qml_sources() writes qmlcachegen's statistics (<file>.cpp.aotstats) only
# when do_qml_aotstats is set in the calling scope — Qt 6.11's qt_add_qml_module() sets it in its
# own scope only, so without this the files of the areas are compiled but not counted.
if(NOT DEFINED QT_QML_GENERATE_AOTSTATS OR QT_QML_GENERATE_AOTSTATS)
    set(do_qml_aotstats ON)
endif()
file(GLOB _brulion_app_areas CONFIGURE_DEPENDS ${CMAKE_CURRENT_SOURCE_DIR}/*/area.cmake)
list(SORT _brulion_app_areas)
foreach(_area IN LISTS _brulion_app_areas)
    include(${_area})
endforeach()

# The C++ that qmlcachegen writes for the app's QML (.rcc/qmlcache/brulion_*_qml.cpp, ~200 files)
# is half of the app's machine code (Android arm64 at -O3: 29 of 54 MB). It is glue — calls into
# the QML engine, property reads and writes, type conversions — so optimised builds compile it for
# size (-Oz; on arm64 the outliner also folds repeated sequences): about 40 % less of that code,
# no measurable change in the app benchmarks (docs/PERFORMANCE.md, L20). Hand-written C++ keeps
# the build type's optimisation. MSVC has no per-file size level that does not clash with /O2.
option(BRULION_QML_CODE_FOR_SIZE
    "Compile the C++ generated from the app's QML for size (-Oz) in optimised builds" ON)
if(BRULION_QML_CODE_FOR_SIZE AND NOT MSVC)
    include(CheckCXXCompilerFlag)
    check_cxx_compiler_flag(-Oz BRULION_HAVE_OZ)
    if(BRULION_HAVE_OZ)
        set(_brulion_qml_size_flag -Oz)
    else()
        set(_brulion_qml_size_flag -Os)
    endif()
    get_target_property(_brulion_qml_cpp brulion SOURCES)
    list(FILTER _brulion_qml_cpp INCLUDE REGEX "/\\.rcc/qmlcache/brulion_.+_(qml|js|mjs)\\.cpp$")
    if(NOT _brulion_qml_cpp)
        message(FATAL_ERROR "BRULION_QML_CODE_FOR_SIZE: no qmlcachegen sources found in the brulion target "
            "(did Qt rename .rcc/qmlcache/<target>_<file>.cpp?)")
    endif()
    set_source_files_properties(${_brulion_qml_cpp} PROPERTIES COMPILE_OPTIONS
        "$<$<CONFIG:Release,MinSizeRel,RelWithDebInfo>:${_brulion_qml_size_flag}>")
    # A precompiled header (cmake/BrulionPch.cmake) is made at the target's level: Clang refuses
    # it for a file compiled for size (__OPTIMIZE_SIZE__ differs).
    get_property(_brulion_multi_config GLOBAL PROPERTY GENERATOR_IS_MULTI_CONFIG)
    if(_brulion_multi_config OR CMAKE_BUILD_TYPE MATCHES "^(Release|MinSizeRel|RelWithDebInfo)$")
        set_source_files_properties(${_brulion_qml_cpp} PROPERTIES SKIP_PRECOMPILE_HEADERS ON)
    endif()
endif()

# Builds that treat warnings as errors (scripts/dev-build.sh, CI, the AppImage, Android with
# BRULION_WERROR) also fail right after linking the app when a binding or function of its QML is
# left to the interpreter (docs/UI.md "Compiled QML"; ctest tst_qml_compiled checks the same).
option(BRULION_QML_COMPILED_CHECK "Fail the build when any of the app's QML is not compiled to C++"
    ${BRULION_WERROR})
# The check (and tst_qml_compiled) also fails on a binding or function that took qmlcachegen longer
# than this to compile: its time grows steeply with the branches of one function (docs/UI.md
# "Compiled QML", "Short functions"). 0: no limit.
set(BRULION_QML_MAX_COMPILE_SECONDS 30 CACHE STRING
    "The longest qmlcachegen may take over one of the app's QML functions or bindings (seconds, 0: no limit)")
if(BRULION_QML_COMPILED_CHECK AND (NOT DEFINED QT_QML_GENERATE_AOTSTATS OR QT_QML_GENERATE_AOTSTATS))
    add_custom_command(TARGET brulion POST_BUILD
        COMMAND ${CMAKE_COMMAND}
                -DLIST=${CMAKE_CURRENT_BINARY_DIR}/.rcc/qmlcache/module_brulion.aotstatslist
                -DSOURCE_DIR=${PROJECT_SOURCE_DIR}
                -DMAX_SECONDS=${BRULION_QML_MAX_COMPILE_SECONDS}
                -P ${PROJECT_SOURCE_DIR}/cmake/BrulionQmlCompiledCheck.cmake
        VERBATIM)
endif()

# Android package (APK/AAB via androiddeployqt): docs/ANDROID.md, scripts/android-build.sh.
# android/ holds the manifest, resources and the Kotlin sources (alarms, permissions,
# notification taps). ABIs come from the configure option QT_ANDROID_ABIS (default: the ABI
# of the Qt used). Qt 6.11 supports API 28 (Android 9) to 36 (Android 16).
if(ANDROID)
    set(BRULION_ANDROID_VERSION_CODE "" CACHE STRING
        "Android versionCode (default: major * 1000000 + minor * 1000 + patch)")
    if(BRULION_ANDROID_VERSION_CODE)
        set(_brulion_version_code ${BRULION_ANDROID_VERSION_CODE})
    else()
        # The formula of the previous (Tauri) Brulion: its installs update to this one.
        math(EXPR _brulion_version_code
            "${PROJECT_VERSION_MAJOR} * 1000000 + ${PROJECT_VERSION_MINOR} * 1000 + ${PROJECT_VERSION_PATCH}")
    endif()
    set_target_properties(brulion PROPERTIES
        QT_ANDROID_PACKAGE_SOURCE_DIR ${PROJECT_SOURCE_DIR}/android
        QT_ANDROID_PACKAGE_NAME io.github.januszbit.brulion
        QT_ANDROID_APP_NAME Brulion
        QT_ANDROID_VERSION_NAME ${PROJECT_VERSION}
        QT_ANDROID_VERSION_CODE ${_brulion_version_code}
        QT_ANDROID_MIN_SDK_VERSION 28
        QT_ANDROID_TARGET_SDK_VERSION 36
        QT_ANDROID_COMPILE_SDK_VERSION 36
        # The native libraries compressed in the APK and unpacked when the app is installed
        # (Gradle's useLegacyPackaging, android:extractNativeLibs="true"): the APK that GitHub and
        # F-Droid hand out whole is less than half as big. The price is on the device — the APK
        # and the unpacked libraries together take more room than the APK alone did, and an
        # update unpacks them again (docs/ANDROID.md "APK size"). Google Play compresses its
        # download either way.
        QT_ANDROID_LEGACY_PACKAGING ON
    )
    # What android/settings.gradle needs to know of this configuration, next to the Gradle project
    # androiddeployqt makes (<this build folder>/android-build): `store=play` for the app for Google
    # Play (BRULION_PLAY) — its package io.github.januszbit.brulion.play and the permissions Play
    # keeps for other kinds of apps left out (android/play/AndroidManifest.xml).
    if(BRULION_PLAY)
        set(_brulion_store play)
    else()
        set(_brulion_store "")
    endif()
    file(CONFIGURE OUTPUT ${CMAKE_CURRENT_BINARY_DIR}/brulion-android.properties
        CONTENT "# Written by src/app/CMakeLists.txt, read by android/settings.gradle.\nstore=${_brulion_store}\n")

    # Shipped APKs (Release, MinSizeRel) without the QML debugging plugins (qmltooling, 12
    # libraries, 1 MB per ABI) that androiddeployqt would deploy with QtQml: they only serve a QML
    # debugger or profiler (-qmljsdebugger), which these builds never start.
    if(CMAKE_BUILD_TYPE MATCHES "^(Release|MinSizeRel)$")
        qt_import_plugins(brulion EXCLUDE_BY_TYPE qmltooling)
    endif()

    # libbrulion is a shared library that only Qt's loader opens (it looks up `main`; the JNI
    # methods are registered with RegisterNatives, src/platform/android/androidbridge.cpp), yet by
    # default it exported every symbol of the static libraries it links (~17 000): their dynamic
    # symbol table and the relocations through it. --exclude-libs,ALL keeps those symbols local
    # (−2.4 MB); main.cpp's `main` stays exported. RELR packs the relative relocations
    # (.rela.dyn, 4 MB → a few KB): API 28 and 29 read them through the DT_ANDROID_RELR tags,
    # API 30+ as well. docs/PERFORMANCE.md, L20.
    target_link_options(brulion PRIVATE "LINKER:--exclude-libs,ALL")
    if(ANDROID_PLATFORM_LEVEL AND ANDROID_PLATFORM_LEVEL GREATER_EQUAL 28)
        target_link_options(brulion PRIVATE
            "LINKER:--pack-dyn-relocs=android+relr" "LINKER:--use-android-relr-tags")
    endif()

    # HTTPS (Nextcloud / WebDAV sync): Qt's OpenSSL TLS plugin loads libssl_3.so and
    # libcrypto_3.so when the first secure connection starts; Qt for Android does not ship them.
    # Bundled as Qt documents it ("Adding OpenSSL Support for Android"): the prebuilt OpenSSL 3 of
    # KDAB/android_openssl (Apache-2.0, docs/ANDROID.md), pinned to one commit and checked by
    # SHA-256, for every ABI of the build (androiddeployqt puts each one into lib/<its ABI>/).
    set(BRULION_ANDROID_OPENSSL_DIR "" CACHE PATH
        "android_openssl checkout with ssl_3/<abi>/lib{crypto,ssl}_3.so (default: download the pinned files)")
    # Builds from source (F-Droid; scripts/android-build.sh with BRULION_ANDROID_OPENSSL=source):
    # BRULION_ANDROID_OPENSSL_DIR is the output of scripts/android-openssl-from-source.sh (the same
    # layout, OpenSSL built with the NDK), whose files cannot match KDAB's sums. That script pins and
    # checks the OpenSSL sources (SHA-256 of the release archive) instead.
    option(BRULION_ANDROID_OPENSSL_CHECK_SHA256
        "Check the OpenSSL libraries against the SHA-256 sums of KDAB's pinned build (OFF: built from source)" ON)
    if(NOT BRULION_ANDROID_OPENSSL_CHECK_SHA256 AND NOT BRULION_ANDROID_OPENSSL_DIR)
        message(FATAL_ERROR "BRULION_ANDROID_OPENSSL_CHECK_SHA256=OFF needs BRULION_ANDROID_OPENSSL_DIR "
            "(scripts/android-openssl-from-source.sh): downloaded libraries are always checked")
    endif()
    # OpenSSL 3.1.8, 16 KB pages for 64-bit ABIs; https://github.com/KDAB/android_openssl. The Nix
    # build (nix/android.nix) passes this commit as BRULION_ANDROID_OPENSSL_DIR: pin the same one in
    # nix/android/openssl.json (nix/android/update-locks.sh --openssl <commit>).
    set(_brulion_openssl_commit b71f1470962019bd89534a2919f5925f93bc5779)
    set(_brulion_openssl_files
        arm64-v8a/libcrypto_3.so=1e6c12ae0c2dadfe9d178d7f80f0ab248a1877a234066098bf5594e5205e5740
        arm64-v8a/libssl_3.so=01d2bd0baac626efd3309f35f99c4b826dd9b885a7e4d14d5b12b3603d3a407f
        armeabi-v7a/libcrypto_3.so=a9d5352e52600e1c1c05d12e3112a479af7a2a3287760e3fcde432a423266b19
        armeabi-v7a/libssl_3.so=a1a9fda0b13d93a30cf103f993c080eafc6e1dee249e1a29d68cd7616dc052a4
        x86_64/libcrypto_3.so=bc4bdd31835659e639c2dc8f0a722342f51230074c23ee3dd6d1fa2353d72db1
        x86_64/libssl_3.so=2af32571317adf90fb7a007756a17dd15cd2469da9ebbd4e973883f8753369c1
        x86/libcrypto_3.so=420507adf9896267252d93e6bbf5eae5d8555a7693c026019980babf51065f3d
        x86/libssl_3.so=5ed7b9c925755af7a0e163b244c535d283869270e55c77777d1cec7cfcfe88d3
    )
    set(_brulion_openssl_abis ${QT_ANDROID_ABIS})
    if(NOT _brulion_openssl_abis)
        set(_brulion_openssl_abis ${CMAKE_ANDROID_ARCH_ABI})
    endif()
    set(_brulion_openssl_libs "")
    foreach(_entry IN LISTS _brulion_openssl_files)
        string(REGEX MATCH "^([^/]+)/([^=]+)=(.+)$" _match "${_entry}")
        set(_abi ${CMAKE_MATCH_1})
        set(_name ${CMAKE_MATCH_2})
        set(_sha256 ${CMAKE_MATCH_3})
        if(NOT _abi IN_LIST _brulion_openssl_abis)
            continue()
        endif()
        if(BRULION_ANDROID_OPENSSL_DIR)
            set(_file ${BRULION_ANDROID_OPENSSL_DIR}/ssl_3/${_abi}/${_name})
        else()
            set(_file ${CMAKE_BINARY_DIR}/android_openssl/${_brulion_openssl_commit}/${_abi}/${_name})
            if(EXISTS ${_file})
                file(SHA256 ${_file} _actual)
            else()
                set(_actual "")
            endif()
            if(NOT _actual STREQUAL _sha256)
                set(_url "https://raw.githubusercontent.com/KDAB/android_openssl/${_brulion_openssl_commit}/ssl_3/${_abi}/${_name}")
                message(STATUS "Downloading ${_url}")
                file(DOWNLOAD ${_url} ${_file}.part TLS_VERIFY ON STATUS _status
                    EXPECTED_HASH SHA256=${_sha256})
                list(GET _status 0 _code)
                if(NOT _code EQUAL 0)
                    file(REMOVE ${_file}.part)
                    message(FATAL_ERROR "Cannot download OpenSSL for Android (${_status}): ${_url}. Offline: "
                        "set BRULION_ANDROID_OPENSSL_DIR to a checkout of KDAB/android_openssl at ${_brulion_openssl_commit}.")
                endif()
                file(RENAME ${_file}.part ${_file})
            endif()
        endif()
        if(NOT EXISTS ${_file})
            message(FATAL_ERROR "${_file} not found (BRULION_ANDROID_OPENSSL_DIR)")
        endif()
        if(BRULION_ANDROID_OPENSSL_CHECK_SHA256)
            file(SHA256 ${_file} _actual)
            if(NOT _actual STREQUAL _sha256)
                message(FATAL_ERROR "${_file}: SHA-256 ${_actual}, expected ${_sha256} (KDAB/android_openssl ${_brulion_openssl_commit}; "
                    "OpenSSL built from source: BRULION_ANDROID_OPENSSL_CHECK_SHA256=OFF)")
            endif()
        endif()
        list(APPEND _brulion_openssl_libs ${_file})
    endforeach()
    foreach(_abi IN LISTS _brulion_openssl_abis)
        if(NOT "${_brulion_openssl_libs}" MATCHES "/${_abi}/libssl_3\\.so")
            message(FATAL_ERROR "No OpenSSL for the Android ABI ${_abi} (src/app/CMakeLists.txt)")
        endif()
    endforeach()
    set_property(TARGET brulion APPEND PROPERTY QT_ANDROID_EXTRA_LIBS ${_brulion_openssl_libs})
endif()

# Browser (Qt for WebAssembly, single-threaded): docs/WEB.md, scripts/wasm-build.sh, which
# assembles the deployable site (our PWA shell from wasm/ + brulion.js/.wasm + qtloader.js).
# The Qt-generated brulion.html in the build directory is only Qt's default page.
if(EMSCRIPTEN)
    # Browser-only output: no Node.js/worker glue in brulion.js.
    target_link_options(brulion PRIVATE "SHELL:-s ENVIRONMENT=web")
endif()

# The functions a start runs laid out first (cmake/BrulionSize.cmake, cmake/startup-order.txt).
brulion_order_startup(brulion)

target_compile_definitions(brulion PRIVATE BRULION_VERSION="${PROJECT_VERSION}")
target_link_libraries(brulion PRIVATE brulion_core brulion_platform Qt6::Quick Qt6::QuickControls2 Qt6::Svg)
if(TARGET brulion_atrament_gallery)
    target_link_libraries(brulion PRIVATE brulion_atrament_gallery)
    target_compile_definitions(brulion PRIVATE BRULION_HAS_ATRAMENT)
    # Pages drawn by Atrament (AtramentView { view: "page" }, AppSettings.editorAtrament).
    if(TARGET brulion_editor_atrament)
        target_link_libraries(brulion PRIVATE brulion_editor_atrament brulion_editor_atrament_qt)
        target_compile_definitions(brulion PRIVATE BRULION_HAS_ATRAMENT_EDITOR)
    endif()
endif()
brulion_set_warnings(brulion)

# -no-obsolete: strings that left the sources are dropped, not kept as vanished entries.
qt_add_translations(brulion
    TS_FILE_DIR ${PROJECT_SOURCE_DIR}/i18n
    TS_FILE_BASE brulion
    QM_FILES_OUTPUT_VARIABLE _brulion_qm_files
    LUPDATE_OPTIONS -no-obsolete)
# The .qm files stored uncompressed (":/i18n/brulion_<lang>.qm"): QTranslator then reads a
# resource where it lies in the program's file, instead of unpacking it onto the heap (the Polish
# one is 1.3 MB; docs/PERFORMANCE.md "Memory: only what is in use").
qt_add_resources(brulion brulion_translations
    PREFIX /i18n
    BASE ${CMAKE_CURRENT_BINARY_DIR}
    FILES ${_brulion_qm_files}
    OPTIONS --no-compress)
# The same translations in the app's entries without Qt Quick (src/app/entry: brulion-atrament on
# Linux, libbrulionatrament.so on Android).
foreach(_entry brulion-atrament brulionatrament)
    if(TARGET ${_entry})
        qt_add_resources(${_entry} ${_entry}_translations
            PREFIX /i18n
            BASE ${CMAKE_CURRENT_BINARY_DIR}
            FILES ${_brulion_qm_files}
            OPTIONS --no-compress)
    endif()
endforeach()

include(GNUInstallDirs)
install(TARGETS brulion
    BUNDLE DESTINATION .
    RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR}
    # Android: the app is a shared library (libbrulion_<abi>.so) packaged by androiddeployqt.
    LIBRARY DESTINATION ${CMAKE_INSTALL_LIBDIR})

# The model on the device (BRULION_LOCAL_AI, cmake/BrulionLocalAi.cmake): the plugin with the model
# runner (src/core/ai: brulion_localai), llama.cpp's libraries and its processor plugins
# (3rdparty/llama) are built with the app and packaged beside it — the app links none of them and
# loads the plugin on first use (shell/localai.h):
#   Linux    <lib>/brulion/        (the app looks in ../<lib>/brulion from its program; the
#                                   AppImage keeps it as it is: scripts/appimage-build.sh)
#   Windows  next to brulion.exe   (built there too, 3rdparty/llama: Windows finds a DLL's own DLLs
#                                   in the program's folder; scripts/windows-build.ps1 packages
#                                   the files <build>/brulion-local-ai.txt lists)
#   Android  lib/<abi>/ of the APK (found by name)
if(BRULION_LOCAL_AI_ENABLED)
    set(_brulion_local_ai brulion_localai ${BRULION_LLAMA_LIBRARIES} ${BRULION_LLAMA_CPU_VARIANTS})
    # … the embedding model's plugin for search by meaning (src/core/semantic) and the speech
    # recognizer's over the same ggml (BRULION_SPEECH, src/core/speech), packaged the same way.
    list(APPEND _brulion_local_ai brulion_semantic)
    if(TARGET brulion_speech)
        list(APPEND _brulion_local_ai brulion_speech)
    endif()
    add_dependencies(brulion ${_brulion_local_ai})
    if(ANDROID)
        # Copied into android-build/libs/<abi>/, where Qt puts the app's own library (and a
        # sanitizer's runtime): Gradle packages every library there. Not QT_ANDROID_EXTRA_LIBS
        # as for OpenSSL above — those Qt's loader loads when the app starts, and these wait for
        # the first question to a model.
        set(_apk_libs_dir ${CMAKE_CURRENT_BINARY_DIR}/android-build/libs/${CMAKE_ANDROID_ARCH_ABI})
        set(_apk_libs "")
        foreach(_lib IN LISTS _brulion_local_ai)
            set(_copy ${_apk_libs_dir}/lib${_lib}.so)
            add_custom_command(OUTPUT ${_copy}
                COMMAND ${CMAKE_COMMAND} -E make_directory ${_apk_libs_dir}
                COMMAND ${CMAKE_COMMAND} -E copy_if_different $<TARGET_FILE:${_lib}> ${_copy}
                DEPENDS ${_lib}
                COMMENT "Copying lib${_lib}.so to the APK folder"
                VERBATIM)
            list(APPEND _apk_libs ${_copy})
        endforeach()
        add_custom_target(brulion_local_ai_apk DEPENDS ${_apk_libs})
        add_dependencies(brulion brulion_local_ai_apk)
    elseif(WIN32)
        # The plugins (MODULE libraries: LIBRARY artifacts even on Windows) and llama.cpp's DLLs
        # next to the program.
        install(TARGETS ${_brulion_local_ai}
            LIBRARY DESTINATION ${CMAKE_INSTALL_BINDIR}
            RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})
        # What the package takes next to brulion.exe, one built file per line: scripts/windows-build.ps1
        # copies them and checks the package has them.
        set(_local_ai_files "")
        foreach(_lib IN LISTS _brulion_local_ai)
            string(APPEND _local_ai_files "$<TARGET_FILE:${_lib}>\n")
        endforeach()
        file(GENERATE OUTPUT ${CMAKE_BINARY_DIR}/brulion-local-ai.txt CONTENT "${_local_ai_files}")
    else()
        install(TARGETS ${_brulion_local_ai}
            LIBRARY DESTINATION ${CMAKE_INSTALL_LIBDIR}/brulion NAMELINK_SKIP
            RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})
    endif()
endif()

# brulion_platform — OS integration (notifications, storage access, WASM persistence).
#   all builds   platform (target, log folder, device), autostart ("Start when you sign in": the
#                Windows Run key over any QSettings — the tests use INI files), appidentity (the
#                Windows AppUserModelID of the toasts; pure helpers everywhere), pickedfiles (the
#                bookkeeping of the browser's file picker, wasm/wasmfiles.h; pure, tested
#                everywhere), pdfpages (PDF pages as pictures: a drawing's backdrop — one backend per
#                build, below; PdfReader: an open PDF drawing parts of pages and finding text for the
#                PDF viewer), pdfsearch (its matcher: pure, tested everywhere), pdftext (its text
#                selection by points, outline titles, links' addresses: pure, tested everywhere), ocr (text
#                recognition of pictures and scanned pages for the search: one backend per build,
#                below), ocrdata (where its engine and models are looked for, its languages: pure,
#                tested everywhere), openexternal (a file
#                handed to the system's app: desktop, Android, a browser tab — one per build, below),
#                openurl (a URL handed to the system's app by the app's opener: QDesktopServices —
#                qturlopener — or the Atrament entry's platform), picturecodec (pictures decoded and
#                encoded without QImage: QImageReader / QImageWriter — qtpicturecodec — or the
#                Atrament entry's platform),
#                externalfiles (which attachments may be handed over: an allow-list by name and first
#                bytes; pure, tested everywhere),
#                documentpaths (the file an Android document URI names: a picked file
#                of the notebook used where it is; pure, tested everywhere), spelldictionaries (where
#                Hunspell's dictionaries are; pure, tested everywhere), spellbackends (spell checking
#                of the editor: one backend per build, below), traywindow (the tray calendar placed
#                by Wayland's layer shell: one backend per build, below), crashreport (a crash's
#                signal, thread and stack on stderr: Linux with glibc, nothing elsewhere),
#                processmemory (the allocator set up to give freed memory back to the system: glibc's
#                thresholds and malloc_trim, Android's purge; nothing elsewhere), capture (a
#                photo from the camera and dictation for the AI chat: one backend per build, below;
#                the hook for a speech recognizer of the app's own), devicefolder (the folder of
#                this device a notebook in the app's storage syncs with: Android's picked folders
#                through android/safstorage, a local folder elsewhere), pty (a program on a
#                pseudo-terminal for the Code mode's terminal panel: POSIX or ConPTY, one backend
#                per build, below).
#                Tests: tests/platform.
qt_add_library(brulion_platform STATIC
    platform.h platform.cpp startupnotification.cpp
    appactivity.h appactivity.cpp
    displayratio.h displayratio.cpp
    clipboard.h clipboard.cpp
    qtclipboard.h qtclipboard.cpp
    openurl.h openurl.cpp
    qturlopener.h qturlopener.cpp
    picturecodec.h picturecodec.cpp
    qtpicturecodec.h qtpicturecodec.cpp
    autostart.h autostart.cpp
    appidentity.h appidentity.cpp
    pickedfiles.h pickedfiles.cpp
    pdfpages.h pdfpages.cpp
    pdfsearch.h pdfsearch.cpp
    pdftext.h pdftext.cpp
    ocr.h
    ocrdata.h ocrdata.cpp
    openexternal.h openexternal.cpp
    externalfiles.h externalfiles.cpp
    documentpaths.h documentpaths.cpp
    spelldictionaries.h spelldictionaries.cpp
    spellbackends.h
    traywindow.h
    crashreport.h crashreport.cpp
    processmemory.h processmemory.cpp
    filesync.h filesync.cpp
    capture.h capture.cpp
    audioencode.h
    devicefolder.h devicefolder.cpp
)
target_include_directories(brulion_platform PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
target_link_libraries(brulion_platform PUBLIC brulion_core brulion_pty Qt6::Gui)
if(WIN32)
    target_link_libraries(brulion_platform PRIVATE psapi) # processmemory.cpp: GetProcessMemoryInfo
endif()
brulion_set_warnings(brulion_platform)
# platform::playStoreBuild(): the app for Google Play (the top CMakeLists.txt's BRULION_PLAY).
set_property(SOURCE platform.cpp APPEND PROPERTY COMPILE_DEFINITIONS
    "BRULION_PLAY_STORE=$<BOOL:${BRULION_PLAY}>")

# PDF pages as pictures (pdfpages.h; sizes and the choice: docs/PERFORMANCE.md "Size"):
# Android — the system's PdfRenderer through JNI (no library); the browser — none (Qt has no Qt PDF
# for WebAssembly); elsewhere PDFium's own C API when its PDFiumConfig.cmake is found (nixpkgs'
# `pdfium`: the Nix build and dev shell — docs/ATRAMENT.md "M5"), else Qt PDF when Qt has the module
# (aqt's `qtpdf`: Windows, the AppImage, CI), else poppler-qt6, else none.
# -DBRULION_PDF_BACKEND=<android|pdfium|qtpdf|poppler|none> chooses one by hand.
set(BRULION_PDF_BACKEND "auto" CACHE STRING "PDF page renderer: auto, pdfium, qtpdf, poppler, android or none")
set(_pdf_backend "${BRULION_PDF_BACKEND}")
if(_pdf_backend STREQUAL "auto")
    if(ANDROID)
        set(_pdf_backend android)
    elseif(EMSCRIPTEN)
        set(_pdf_backend none)
    else()
        find_package(PDFium CONFIG QUIET)
        if(NOT TARGET pdfium)
            find_package(Qt6 QUIET COMPONENTS Pdf)
        endif()
        if(TARGET pdfium)
            set(_pdf_backend pdfium)
        elseif(TARGET Qt6::Pdf)
            set(_pdf_backend qtpdf)
        else()
            find_package(PkgConfig QUIET)
            if(PkgConfig_FOUND)
                pkg_check_modules(POPPLER_QT6 QUIET IMPORTED_TARGET GLOBAL poppler-qt6)
            endif()
            if(TARGET PkgConfig::POPPLER_QT6)
                set(_pdf_backend poppler)
            else()
                set(_pdf_backend none)
            endif()
        endif()
    endif()
endif()
if(_pdf_backend STREQUAL "pdfium")
    if(NOT TARGET pdfium)
        find_package(PDFium CONFIG REQUIRED)
    endif()
    # (Imported here; every target linking the static brulion_platform links it too.)
    set_target_properties(pdfium PROPERTIES IMPORTED_GLOBAL TRUE)
    target_sources(brulion_platform PRIVATE pdfpages_pdfium.cpp)
    target_link_libraries(brulion_platform PRIVATE pdfium)
elseif(_pdf_backend STREQUAL "qtpdf")
    find_package(Qt6 REQUIRED COMPONENTS Pdf)
    # Seen by every target that links brulion_platform (Qt's finalizer walks their libraries in
    # their own directories; found here, the target is this directory's only). Qt 6.12 finds it
    # already with Gui (its QPdfPlugin's dependencies) in the top directory, where every
    # directory sees it — and where only that directory may make it global.
    get_target_property(_pdf_global Qt6::Pdf IMPORTED_GLOBAL)
    get_directory_property(_pdf_here_targets IMPORTED_TARGETS)
    if(NOT _pdf_global AND "Qt6::Pdf" IN_LIST _pdf_here_targets)
        set_target_properties(Qt6::Pdf PROPERTIES IMPORTED_GLOBAL TRUE)
    endif()
    target_sources(brulion_platform PRIVATE pdfpages_qtpdf.cpp)
    target_link_libraries(brulion_platform PRIVATE Qt6::Pdf)
elseif(_pdf_backend STREQUAL "poppler")
    if(NOT TARGET PkgConfig::POPPLER_QT6)
        find_package(PkgConfig REQUIRED)
        pkg_check_modules(POPPLER_QT6 REQUIRED IMPORTED_TARGET GLOBAL poppler-qt6)
    endif()
    target_sources(brulion_platform PRIVATE pdfpages_poppler.cpp)
    target_link_libraries(brulion_platform PRIVATE PkgConfig::POPPLER_QT6)
elseif(_pdf_backend STREQUAL "android")
    target_sources(brulion_platform PRIVATE pdfpages_android.cpp)
elseif(_pdf_backend STREQUAL "none")
    target_sources(brulion_platform PRIVATE pdfpages_none.cpp)
else()
    message(FATAL_ERROR "BRULION_PDF_BACKEND: unknown backend '${BRULION_PDF_BACKEND}'")
endif()
message(STATUS "Brulion: PDF pages through ${_pdf_backend} (src/platform/pdfpages.h)")

# Text recognition (OCR) of pictures and scanned PDF pages for the search (ocr.h; docs/UI.md
# "Searching attachments"): on the desktop Tesseract, loaded at run time through its C API
# (ocr_tesseract.cpp — no headers or library at build time); none on Android (docs/ANDROID.md: the
# NDK build of Tesseract and its models would add ~25 MB per ABI) and in the browser.
# BRULION_TESSERACT_LIBRARY names the library to load first (the Nix package's store path; the
# environment variable of the same name wins at run time), BRULION_TESSDATA_DIRS folders with its
# models (*.traineddata). -DBRULION_OCR_BACKEND=<tesseract|none> chooses by hand.
set(BRULION_OCR_BACKEND "auto" CACHE STRING "OCR of pictures and scanned pages: auto, tesseract or none")
set(BRULION_TESSERACT_LIBRARY "" CACHE STRING "The Tesseract library the app loads first (a path)")
set(BRULION_TESSDATA_DIRS "" CACHE STRING "Folders (;-separated) with Tesseract's models (*.traineddata)")
set(_ocr_backend "${BRULION_OCR_BACKEND}")
if(_ocr_backend STREQUAL "auto")
    if(ANDROID OR EMSCRIPTEN)
        set(_ocr_backend none)
    else()
        set(_ocr_backend tesseract)
    endif()
endif()
if(_ocr_backend STREQUAL "tesseract")
    target_sources(brulion_platform PRIVATE ocr_tesseract.cpp)
    if(BRULION_TESSERACT_LIBRARY)
        set_property(SOURCE ocr_tesseract.cpp APPEND PROPERTY COMPILE_DEFINITIONS
            "BRULION_TESSERACT_LIBRARY=\"${BRULION_TESSERACT_LIBRARY}\"")
    endif()
    if(BRULION_TESSDATA_DIRS)
        # '|' between the folders: a ';' would split the definition (a CMake list).
        string(REPLACE "\"" "" _tessdata_dirs "${BRULION_TESSDATA_DIRS}")
        string(REPLACE ";" "|" _tessdata_dirs "${_tessdata_dirs}")
        set_property(SOURCE ocr_tesseract.cpp APPEND PROPERTY COMPILE_DEFINITIONS
            "BRULION_TESSDATA_DIRS=\"${_tessdata_dirs}\"")
    endif()
elseif(_ocr_backend STREQUAL "none")
    target_sources(brulion_platform PRIVATE ocr_none.cpp)
else()
    message(FATAL_ERROR "BRULION_OCR_BACKEND: unknown backend '${BRULION_OCR_BACKEND}'")
endif()
set(BRULION_OCR_BACKEND_USED "${_ocr_backend}" CACHE INTERNAL "The OCR backend of this build")
message(STATUS "Brulion: OCR through ${_ocr_backend} (src/platform/ocr.h)")

# Spell checking of the editor (spellbackends.h; docs/UI.md "Spell checking"): Android — the
# system's spell checker through JNI (nothing in the APK); the browser — none; elsewhere Hunspell
# when the build has it (the system's through pkg-config: the Nix package, the AppImage's
# libhunspell-dev; or compiled from an unpacked Hunspell release given as
# BRULION_HUNSPELL_SOURCE_DIR: Windows, scripts/windows-build.ps1), else none — the app then hides
# spell checking. The dictionaries are found at run time (spelldictionaries.h);
# BRULION_SPELL_DICTIONARY_DIRS adds folders to look in (the Nix package: the store paths of the
# Polish and English ones). -DBRULION_SPELL_BACKEND=<android|hunspell|none> chooses by hand.
set(BRULION_SPELL_BACKEND "auto" CACHE STRING "Spell checking: auto, hunspell, android or none")
set(BRULION_HUNSPELL_SOURCE_DIR "" CACHE PATH
    "An unpacked Hunspell release (hunspell-1.7.x) to compile in when the system has no Hunspell")
set(BRULION_SPELL_DICTIONARY_DIRS "" CACHE STRING
    "Folders (;-separated) with Hunspell dictionaries the app looks in besides DICPATH and the system's")
set(_spell_backend "${BRULION_SPELL_BACKEND}")
if(_spell_backend STREQUAL "auto" OR _spell_backend STREQUAL "hunspell")
    if(ANDROID AND _spell_backend STREQUAL "auto")
        set(_spell_backend android)
    elseif(EMSCRIPTEN AND _spell_backend STREQUAL "auto")
        set(_spell_backend none)
    else()
        include(${PROJECT_SOURCE_DIR}/cmake/BrulionHunspell.cmake)
        brulion_find_hunspell(_hunspell_target)
        if(_hunspell_target)
            set(_spell_backend hunspell)
        elseif(_spell_backend STREQUAL "hunspell")
            message(FATAL_ERROR "BRULION_SPELL_BACKEND=hunspell: no Hunspell (pkg-config hunspell, or BRULION_HUNSPELL_SOURCE_DIR)")
        else()
            set(_spell_backend none)
        endif()
    endif()
endif()
if(_spell_backend STREQUAL "hunspell")
    target_sources(brulion_platform PRIVATE spell_hunspell.cpp)
    target_link_libraries(brulion_platform PRIVATE ${_hunspell_target} brulion_core_spell)
    if(BRULION_SPELL_DICTIONARY_DIRS)
        # '|' between the folders: a ';' would split the definition (a CMake list).
        string(REPLACE "\"" "" _spell_dirs "${BRULION_SPELL_DICTIONARY_DIRS}")
        string(REPLACE ";" "|" _spell_dirs "${_spell_dirs}")
        set_property(SOURCE spell_hunspell.cpp APPEND PROPERTY COMPILE_DEFINITIONS
            "BRULION_SPELL_DICTIONARY_DIRS=\"${_spell_dirs}\"")
    endif()
elseif(_spell_backend STREQUAL "android")
    target_sources(brulion_platform PRIVATE spell_android.cpp)
elseif(_spell_backend STREQUAL "none")
    target_sources(brulion_platform PRIVATE spell_none.cpp)
else()
    message(FATAL_ERROR "BRULION_SPELL_BACKEND: unknown backend '${BRULION_SPELL_BACKEND}'")
endif()
set(BRULION_SPELL_BACKEND_USED "${_spell_backend}" CACHE INTERNAL "The spell checking backend of this build")
message(STATUS "Brulion: spell checking through ${_spell_backend} (src/platform/spellbackends.h)")

# A photo from the camera and dictation for the AI chat (capture.h): Android — the system's camera
# app and speech recognizer through intents (MediaCapture.kt); elsewhere none (a speech recognizer
# of the app's own registers itself: setSpeechRecognizer).
if(ANDROID)
    target_sources(brulion_platform PRIVATE capture_android.cpp)
else()
    target_sources(brulion_platform PRIVATE capture_none.cpp)
endif()

# A WAV recording made into M4A by the system's encoder (audioencode.h): Android — MediaCodec and
# MediaMuxer (AudioEncoder.kt); elsewhere none.
if(ANDROID)
    target_sources(brulion_platform PRIVATE audioencode_android.cpp)
else()
    target_sources(brulion_platform PRIVATE audioencode_none.cpp)
endif()

# A program on a pseudo-terminal: brulion_pty (pty.cmake, which the top CMakeLists.txt includes).

# A file handed to the system's app (openexternal.h): Android's ACTION_VIEW, the browser's new tab
# (wasm/wasmopen.cpp, below), the desktop's default app.
if(ANDROID)
    target_sources(brulion_platform PRIVATE openexternal_android.cpp)
elseif(NOT EMSCRIPTEN)
    target_sources(brulion_platform PRIVATE openexternal_desktop.cpp)
endif()

# Android: JNI bridge to the Kotlin side in android/src (alarms, permissions, notification
# taps) — docs/ANDROID.md. Include as "android/androidbridge.h".
if(ANDROID)
    target_sources(brulion_platform PRIVATE
        android/androidbridge.h android/androidbridge.cpp
        android/safstorage.h android/safstorage.cpp
    )
    option(BRULION_ANDROID_SELFTEST
        "Also build brulion_android_selftest, an APK exercising the bridge on a device/emulator" OFF)
    if(BRULION_ANDROID_SELFTEST)
        add_subdirectory(android/selftest)
    endif()
endif()

# WebAssembly: IndexedDB persistence (IDBFS), browser notifications, shares handed over by another
# tab (the share target), the browser's file picker and downloads (wasmfiles: Qt's private
# QWasmLocalFileAccess, hence Qt6::GuiPrivate — no Qt Widgets in the browser build), loading-screen
# bridge and the self-tests (?selftest=…) — docs/WEB.md. Include as "wasm/wasmstorage.h" etc.
if(EMSCRIPTEN)
    target_sources(brulion_platform PRIVATE
        wasm/wasmstorage.h wasm/wasmstorage.cpp
        wasm/wasmnotifier.h wasm/wasmnotifier.cpp
        wasm/wasmshare.h wasm/wasmshare.cpp
        wasm/wasmshell.h wasm/wasmshell.cpp
        wasm/wasmfiles.h wasm/wasmfiles.cpp
        wasm/wasmselftest.h wasm/wasmselftest.cpp
        wasm/wasmopen.h wasm/wasmopen.cpp
        wasm/wasmmedia.h wasm/wasmmedia.cpp
    )
    set(QT_NO_PRIVATE_MODULE_WARNING ON)
    find_package(Qt6 REQUIRED COMPONENTS GuiPrivate)
    target_link_libraries(brulion_platform PRIVATE Qt6::GuiPrivate)
    # IDBFS is an Emscripten JS library; it must be linked into the final executable.
    target_link_options(brulion_platform INTERFACE "-lidbfs.js")
endif()

# The tray calendar under Wayland (traywindow.h; docs/UI.md "The tray calendar"): a layer-shell
# surface through KDE's LayerShellQt when found (the Nix package: kdePackages.layer-shell-qt, built
# against the same Qt — it uses Qt's private Wayland client API), else an ordinary window the
# compositor places (the AppImage, Windows, Android, the browser). -DBRULION_LAYER_SHELL=<ON|OFF>
# chooses by hand.
set(BRULION_LAYER_SHELL "auto" CACHE STRING "The tray calendar as a Wayland layer-shell surface (LayerShellQt): auto, ON or OFF")
set(_layer_shell OFF)
if(BRULION_LAYER_SHELL STREQUAL "auto")
    if(UNIX AND NOT APPLE AND NOT ANDROID AND NOT EMSCRIPTEN)
        find_package(LayerShellQt CONFIG QUIET)
        if(TARGET LayerShellQt::Interface)
            set(_layer_shell ON)
        endif()
    endif()
elseif(BRULION_LAYER_SHELL)
    find_package(LayerShellQt CONFIG REQUIRED)
    set(_layer_shell ON)
endif()
if(_layer_shell)
    target_sources(brulion_platform PRIVATE traywindow_layershell.cpp)
    target_link_libraries(brulion_platform PRIVATE LayerShellQt::Interface)
    message(STATUS "Brulion: the tray calendar through LayerShellQt on Wayland (src/platform/traywindow.h)")
else()
    target_sources(brulion_platform PRIVATE traywindow_none.cpp)
    message(STATUS "Brulion: the tray calendar without layer shell (src/platform/traywindow.h)")
endif()

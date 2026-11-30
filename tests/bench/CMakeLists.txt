# Benchmarks of the core modules (QtTest QBENCHMARK, one executable per area). Built only with
# -DBRULION_BUILD_BENCHMARKS=ON (tests/CMakeLists.txt); scripts/bench.sh configures a Release
# build dir, builds the target `brulion_benchmarks`, runs every suite N times with `-csv` and
# summarises / compares the results. benchdata.h holds the shared generators.
# Registered with ctest under the label "bench" (`ctest -L bench`; `ctest -LE bench` skips them).
add_custom_target(brulion_benchmarks)

# The hash of the sources above, recomputed on every build (sourcehash.cmake): a content change
# rebuilds the suites that use the file even when its mtime is older than the build, and each
# binary carries the hash, which scripts/bench.sh checks against the source tree.
set(_bench_gen ${CMAKE_CURRENT_BINARY_DIR}/sourcehash)
file(GLOB _bench_sources RELATIVE ${CMAKE_CURRENT_SOURCE_DIR} CONFIGURE_DEPENDS
     ${CMAKE_CURRENT_SOURCE_DIR}/*.cpp ${CMAKE_CURRENT_SOURCE_DIR}/*.h ${CMAKE_CURRENT_SOURCE_DIR}/*.cmake
     ${CMAKE_CURRENT_SOURCE_DIR}/CMakeLists.txt)
set(_bench_stamps "")
foreach(_f IN LISTS _bench_sources)
    list(APPEND _bench_stamps ${_bench_gen}/stamps/${_f}.sha256)
endforeach()
set(_bench_hash_args -DSOURCE_DIR=${CMAKE_CURRENT_SOURCE_DIR} -DOUTPUT_DIR=${_bench_gen}
                     -P ${CMAKE_CURRENT_SOURCE_DIR}/sourcehash.cmake)
# Once at configure time, so the generated files exist before the first build.
execute_process(COMMAND ${CMAKE_COMMAND} ${_bench_hash_args} COMMAND_ERROR_IS_FATAL ANY)
add_custom_target(brulion_bench_source_hash
    COMMAND ${CMAKE_COMMAND} ${_bench_hash_args}
    BYPRODUCTS ${_bench_gen}/benchsourcehash.cpp ${_bench_stamps}
    COMMENT "Hashing the benchmark sources"
    VERBATIM)

function(brulion_add_bench name)
    cmake_parse_arguments(ARG "" "" "SOURCES;LIBS" ${ARGN})
    qt_add_executable(${name} ${ARG_SOURCES} benchdata.h ${_bench_gen}/benchsourcehash.cpp)
    add_dependencies(${name} brulion_bench_source_hash)
    foreach(_src IN LISTS ARG_SOURCES)
        set_property(SOURCE ${_src} APPEND PROPERTY OBJECT_DEPENDS
                     ${_bench_gen}/stamps/${_src}.sha256 ${_bench_gen}/stamps/benchdata.h.sha256)
    endforeach()
    target_link_libraries(${name} PRIVATE Qt6::Test ${ARG_LIBS})
    target_include_directories(${name} PRIVATE ${CMAKE_CURRENT_SOURCE_DIR})
    target_compile_definitions(${name} PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
    brulion_set_warnings(${name})
    add_dependencies(brulion_benchmarks ${name})
    add_test(NAME ${name} COMMAND ${name})
    set_tests_properties(${name} PROPERTIES LABELS bench ENVIRONMENT "QT_QPA_PLATFORM=offscreen")
endfunction()

brulion_add_bench(bench_text SOURCES bench_text.cpp LIBS brulion_core_text)
brulion_add_bench(bench_dates SOURCES bench_dates.cpp LIBS brulion_core_dates)
brulion_add_bench(bench_calc SOURCES bench_calc.cpp LIBS brulion_core_calc)
brulion_add_bench(bench_markdown SOURCES bench_markdown.cpp LIBS brulion_core_markdown)
brulion_add_bench(bench_index SOURCES bench_index.cpp LIBS brulion_core_index brulion_core_vault brulion_core_notebook)
brulion_add_bench(bench_vault SOURCES bench_vault.cpp LIBS brulion_core_vault)
# The in-memory WebDAV server of the sync tests (tests/core/sync) drives SyncEngine.
brulion_add_bench(bench_sync SOURCES bench_sync.cpp LIBS brulion_sync_testsupport)
brulion_add_bench(bench_reminders SOURCES bench_reminders.cpp LIBS brulion_core_reminders)
brulion_add_bench(bench_io SOURCES bench_io.cpp LIBS brulion_core_io)
# One item per page (Z10 stage C): the editor's height sum tree and scroll anchor (pure, in
# brulion_editor).
if(TARGET brulion_editor)
    brulion_add_bench(bench_rowheights SOURCES bench_rowheights.cpp LIBS brulion_editor)
endif()
# The block editor drawn by Atrament against M2's gate (docs/ATRAMENT.md "Roadmap"): memory per
# block, the frames of a scroll through 1 000 blocks, a keystroke.
if(TARGET brulion_editor_atrament)
    brulion_add_bench(bench_atrament_page SOURCES bench_atrament_page.cpp LIBS brulion_editor_atrament)
    # (Its gpuFrames: the GPU renderer's CPU side, where the build has WebGPU.)
    if(TARGET brulion_atrament_webgpu)
        target_link_libraries(bench_atrament_page PRIVATE brulion_atrament_webgpu)
        target_compile_definitions(bench_atrament_page PRIVATE BRULION_BENCH_WEBGPU)
    endif()
    # The journal stream with a 1 000-block day: its first frame, the wheel through it, the rows a
    # frame lays out of it.
    brulion_add_bench(bench_atrament_journal SOURCES bench_atrament_journal.cpp LIBS brulion_editor_atrament)
endif()
# The views drawn by Atrament (docs/ATRAMENT.md "The views in Atrament (M3)"): a scroll through
# 1 000 tasks and 1 000 search results, the month's grid moving its selected day.
if(TARGET brulion_views_atrament)
    brulion_add_bench(bench_atrament_views SOURCES bench_atrament_views.cpp LIBS brulion_views_atrament Qt6::Gui)
    target_include_directories(bench_atrament_views PRIVATE ${PROJECT_SOURCE_DIR}/tests/app/planning)
endif()
# An extension's view drawn by Atrament (docs/ATRAMENT.md "Extension views (stream 8)"): a 900-line
# view's render, its first frame, the wheel through it, a check ticked, the heap a line takes.
if(TARGET brulion_extensionviews_atrament)
    brulion_add_bench(bench_atrament_extensionview SOURCES bench_atrament_extensionview.cpp
        LIBS brulion_extensionviews_atrament brulion_core_index brulion_core_vault Qt6::Gui)
endif()
# Atrament's page in a real window (Wayland's own platform, or Qt Quick with the QRhi renderer),
# measured as docs/GPUI-EVALUATION.md measures the GPUI prototype: a program, not a ctest.
if(TARGET brulion_editor_atrament)
    qt_add_executable(bench_atrament_window bench_atrament_window.cpp atramentbenchpage.h)
    # (The qt host's variant: Atrament's Qt Quick host itself, no longer behind the editor's model.)
    target_link_libraries(bench_atrament_window PRIVATE brulion_editor_atrament brulion_atrament_qt Qt6::Gui Qt6::Quick)
    target_include_directories(bench_atrament_window PRIVATE ${CMAKE_CURRENT_SOURCE_DIR})
    target_compile_definitions(bench_atrament_window PRIVATE BRULION_SOURCE_DIR="${PROJECT_SOURCE_DIR}")
    if(TARGET brulion_atrament_wayland)
        target_link_libraries(bench_atrament_window PRIVATE brulion_atrament_wayland)
        target_compile_definitions(bench_atrament_window PRIVATE BRULION_BENCH_WAYLAND)
    endif()
    brulion_set_warnings(bench_atrament_window)
    add_dependencies(brulion_benchmarks bench_atrament_window)
endif()

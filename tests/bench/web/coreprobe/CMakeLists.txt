# The core in the browser without the app (docs/ATRAMENT.md "M5 in the browser", step 1): every
# library of src/core linked whole (--whole-archive) into one wasm with QtCore, QtNetwork and QtGui
# (the core's io module uses QTextDocument) — the upper bound of what the app's core costs on a
# first visit, its functions named (--profiling-funcs) for a breakdown by library. A measurement,
# configured only with -DBRULION_WEB_CORE_PROBE=ON in a Qt for WebAssembly build
# (scripts/web-core-probe.sh).
qt_add_executable(brulion-core-probe probe.cpp)
get_target_property(_core_libs brulion_core INTERFACE_LINK_LIBRARIES)
target_link_libraries(brulion-core-probe PRIVATE "$<LINK_LIBRARY:WHOLE_ARCHIVE,${_core_libs}>")
# (--no-gc-sections: every function of the archives kept, so nothing of the core is dropped as
# unreached — the bound; without it the linker keeps only what main() reaches, Qt's start. The
# core's symbols are hidden, so exporting them all would not keep them.)
target_link_options(brulion-core-probe PRIVATE --profiling-funcs -sALLOW_MEMORY_GROWTH=1
    -sERROR_ON_UNDEFINED_SYMBOLS=0 -Wl,--no-gc-sections)
brulion_set_warnings(brulion-core-probe)

# The lower side: the core as the app reaches it at a notebook's opening (reached.cpp); the linker
# drops what is not reached, as in the app.
qt_add_library(brulion_core_probe_reach STATIC reach.cpp reach.h)
target_include_directories(brulion_core_probe_reach PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
target_link_libraries(brulion_core_probe_reach PUBLIC brulion_core)
brulion_set_warnings(brulion_core_probe_reach)
qt_add_executable(brulion-core-probe-reached reached.cpp)
target_link_libraries(brulion-core-probe-reached PRIVATE brulion_core_probe_reach)
target_link_options(brulion-core-probe-reached PRIVATE --profiling-funcs -sALLOW_MEMORY_GROWTH=1)
brulion_set_warnings(brulion-core-probe-reached)

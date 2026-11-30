# Qt's event dispatcher over a platform's own loop (qtdispatcher.h over loophost.h): the app's
# entry without Qt Quick, whose C++ is QtCore's while the loop is Atrament's platform's (Linux's
# EventLoop, Android's looper). QtCore only, and only where Qt is; loophost.h is header-only and
# Qt-free, so the platforms implement it without Qt (D2). Only the app's entries (and their adapters,
# such as freedesktop's brulion_atrament_qtloophost) link this target — never the framework's areas
# or the platforms' libraries.
find_package(Qt6 QUIET COMPONENTS Core)
if(NOT TARGET Qt6::Core)
    return()
endif()
add_library(brulion_atrament_qtloop STATIC qtdispatcher.cpp qtdispatcher.h loophost.h)
set_target_properties(brulion_atrament_qtloop PROPERTIES AUTOMOC ON)
target_include_directories(brulion_atrament_qtloop PUBLIC ${PROJECT_SOURCE_DIR}/src/atrament)
target_link_libraries(brulion_atrament_qtloop PUBLIC brulion_atrament_ui Qt6::Core)
brulion_set_warnings(brulion_atrament_qtloop)

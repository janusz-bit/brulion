# Atrament in the browser with no Qt (docs/ATRAMENT.md "M4, the browser"). `web`: the pure parts —
# the DOM's keys, buttons, wheels and cursors as Atrament's, WebInput routing the page's events,
# the accessibility tree as the page's hidden DOM — built everywhere, so its tests run natively.
brulion_add_atrament_module(web SOURCES webaccessibility.cpp webaccessibility.h webinput.cpp webinput.h DEPS ui)

# `webplatform`: the platform itself — Emscripten's timers and the page's script (atramentweb.js,
# linked into every program that uses it).
# (Not in the Qt app's browser build, which shows Atrament through Qt: Atrament alone,
# scripts/atrament-cross — or beside QtCore in the page probe, BRULION_WEB_PAGE_PROBE.)
if(EMSCRIPTEN AND (NOT TARGET Qt6::Core OR BRULION_WEB_PAGE_PROBE))
    brulion_add_atrament_module(webplatform SOURCES webplatform.cpp webplatform.h DEPS web raster gpupresent)
    target_link_options(brulion_atrament_webplatform INTERFACE
        "--js-library=${CMAKE_CURRENT_SOURCE_DIR}/atramentweb.js")
    set_property(TARGET brulion_atrament_webplatform APPEND PROPERTY INTERFACE_LINK_DEPENDS
        ${CMAKE_CURRENT_SOURCE_DIR}/atramentweb.js)
endif()

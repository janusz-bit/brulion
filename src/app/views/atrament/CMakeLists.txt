# brulion_views_atrament — the app's views drawn by Atrament beside the editor (docs/ATRAMENT.md
# "The views in Atrament (M3)"): TasksView over TaskListModel, SearchResultsView over
# SearchResultModel's roles, AgendaView over CalendarModel's (ModelRows: a model's rows as a list's
# heights; taskbox: the task's box both draw). Built where the editor drawn by
# Atrament is (src/app/views/area.cmake).
qt_add_library(brulion_views_atrament STATIC
    modelrows.h modelrows.cpp
    tasksview.h tasksview.cpp
    searchview.h searchview.cpp
    pagesview.h pagesview.cpp
    tagsview.h tagsview.cpp
    graphview.h graphview.cpp
    pictureview.h pictureview.cpp
    pdfpagesview.h pdfpagesview.cpp
    mediascreenview.h mediascreenview.cpp
    canvasboardview.h canvasboardview.cpp
    drawingpaperview.h drawingpaperview.cpp
    listcursor.h
    matchspans.h
    searchfield.h searchfield.cpp
    settingsview.h settingsview.cpp
    diffview.h diffview.cpp
    agendaview.h agendaview.cpp
    planningrow.h planningrow.cpp
    daypanelview.h daypanelview.cpp
    monthview.h monthview.cpp
    weekview.h weekview.cpp
    calendarkeys.h calendarkeys.cpp
    codelinesview.h codelinesview.cpp
    chatblocks.h chatblocks.cpp
    chattranscript.h chattranscript.cpp
    bottomnav.h bottomnav.cpp statusbar.h statusbar.cpp keycaps.h keycaps.cpp toasts.h toasts.cpp pagetree.h pagetree.cpp
    bottomnav.h bottomnav.cpp statusbar.h statusbar.cpp keycaps.h keycaps.cpp toasts.h toasts.cpp
    palette.h palette.cpp
    sideways.h sideways.cpp
    taskbox.h taskbox.cpp
    newlookchips.h newlookchips.cpp
    lookmap.h
    partrecorder.h
)
target_include_directories(brulion_views_atrament PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
target_link_libraries(brulion_views_atrament PUBLIC brulion_planning brulion_content brulion_pdfview brulion_canvasview brulion_drawing brulion_editor_atrament brulion_atrament_ui Qt6::Core Qt6::Gui
    brulion_core_calc brulion_ui_helpers
    PRIVATE brulion_core_chat)
brulion_set_warnings(brulion_views_atrament)

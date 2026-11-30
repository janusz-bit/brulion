# brulion_extensionviews_atrament — an extension's view drawn by Atrament (extensionpageview.h)
# over the shell's ExtensionViewModel (src/app/shell/extensionviewmodel.h: the typed lines of
# extensions/viewtree.h). Built where the views drawn by Atrament are (src/app/extensionviews/area.cmake).
qt_add_library(brulion_extensionviews_atrament STATIC
    extensionpageview.h extensionpageview.cpp extensionfields.cpp extensioncharts.cpp extensionpictures.cpp extensionparts.cpp
)
target_include_directories(brulion_extensionviews_atrament PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
target_link_libraries(brulion_extensionviews_atrament PUBLIC brulion_shell brulion_views_atrament brulion_editor_atrament
    brulion_atrament_ui Qt6::Core Qt6::Gui)
brulion_set_warnings(brulion_extensionviews_atrament)

# The app's entry without Qt Quick (docs/ATRAMENT.md "The app's entry", M4's gate): brulion_app_entry
# (appentry.h: makeApp / openApp, no platform code) over the shell's Workspace and the editor drawn
# by Atrament, where the build has it. Each platform's main links it (entry/linux).
if(TARGET brulion_editor_atrament)
    add_subdirectory(entry)
endif()

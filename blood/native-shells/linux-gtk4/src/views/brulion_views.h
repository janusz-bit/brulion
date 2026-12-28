/*
 * Brulion Linux GTK4 Shell — Modular View Builders & Refreshers
 */

#ifndef BRULION_GTK_VIEWS_H
#define BRULION_GTK_VIEWS_H

#include "brulion_gtk_shell.h"

/* views_notes.c: page, journal, calendar, tasks, flashcards, habits, gym */
void brulion_views_build_notes(BrulionAppState *app);
void brulion_views_refresh_notes_dest(BrulionAppState *app, const char *dest_id);

/* views_knowledge.c: canvas, bases, allPages, tags, graph, search, attachments, pdf, webViewer */
void brulion_views_build_knowledge(BrulionAppState *app);
void brulion_views_refresh_knowledge_dest(BrulionAppState *app, const char *dest_id);

/* views_code_ext.c: agents, projects, extensions, extension */
void brulion_views_build_code_ext(BrulionAppState *app);
void brulion_views_refresh_code_ext_dest(BrulionAppState *app, const char *dest_id);

/* views_settings.c: all 20 SettingsSectionId sections */
void brulion_views_build_settings(BrulionAppState *app);
void brulion_views_refresh_settings(BrulionAppState *app, const char *section_id);
void brulion_views_retranslate_settings(BrulionAppState *app);

/* views_aux.c: StartView, IntroView, DrawingBoard, ScanView, BackupsView, LogsView */
GtkWindow *brulion_views_create_aux_dialog(BrulionAppState *app, const char *aux_id);
void brulion_views_draw_add_point(BrulionAppState *app, double x, double y, bool new_stroke);
void brulion_views_draw_clear(BrulionAppState *app);
void brulion_views_draw_render(BrulionAppState *app, cairo_t *cr, int width, int height);

/* Shared view layout helper */
GtkWidget *brulion_view_make_scrolled_shell(
    BrulionAppState *app,
    const char *dest_id,
    GtkWidget **out_inner_box
);
GtkWidget *brulion_view_make_output_card(const char *initial_text, GtkLabel **out_label);
GtkWidget *brulion_view_make_banner(const char *text, const char *extra_css);

#endif /* BRULION_GTK_VIEWS_H */

/*
 * Brulion Linux Desktop Native Shell — Shared GTK4 + Libadwaita Shell State
 */

#ifndef BRULION_GTK_SHELL_H
#define BRULION_GTK_SHELL_H

#include "brulion_gtk_controller.h"

#include <adwaita.h>
#include <gtk/gtk.h>

#define BRULION_DRAW_MAX_POINTS 4096u
#define BRULION_DRAW_MAX_STROKES 256u

typedef struct BrulionDrawPoint {
    double x;
    double y;
} BrulionDrawPoint;

typedef struct BrulionDrawStroke {
    size_t start;
    size_t count;
    double r;
    double g;
    double b;
    double width;
} BrulionDrawStroke;

typedef struct BrulionAppState {
    BrulionGtkController ctrl;
    AdwApplication *adw_app;
    AdwApplicationWindow *window;
    GtkStack *root_stack;
    GtkWidget *window_root;
    GtkWidget *lock_cover;
    GtkPasswordEntry *lock_pin_entry;
    GtkButton *lock_unlock_btn;
    GtkLabel *lock_error_label;
    bool app_locked;
    GtkWidget *rail_scroll;
    GtkWidget *rail_box;
    GtkWidget *rail_buttons[BRULION_DESTINATION_COUNT];
    GtkWidget *aux_buttons[BRULION_AUX_VIEW_COUNT];

    AdwNavigationSplitView *nav_split;
    AdwOverlaySplitView *inspector_split;
    GtkWidget *header_bar;
    GtkWidget *title_widget;
    GtkWidget *save_btn;
    GtkWidget *theme_btn;
    GtkWidget *focus_btn;
    GtkWidget *palette_btn;
    GtkWidget *inspector_btn;
    GtkWidget *vim_toggle_btn;
    GtkWidget *mobile_menu_btn;

    GtkListBox *page_list;
    GtkSearchEntry *sidebar_search;
    AdwBanner *tcb_banner;
    AdwBanner *host_banner;
    GtkStack *view_stack;

    GtkWidget *vim_bar;
    GtkEntry *vim_entry;
    GtkLabel *vim_mode_lbl;
    GtkLabel *vim_output_lbl;

    GtkWidget *statusbar;
    GtkLabel *status_label;
    GtkLabel *inspector_label;

    /* Core editor widgets */
    GtkTextView *editor_view;
    GtkTextBuffer *editor_buffer;
    bool suppress_editor_dirty;
    bool editor_dirty;

    /* Destination view live readout widgets */
    GtkLabel *dest_title_labels[BRULION_DESTINATION_COUNT];
    GtkLabel *journal_output;
    GtkEntry *journal_capture_entry;
    GtkCalendar *calendar_widget;
    GtkLabel *calendar_output;
    GtkLabel *tasks_output;
    GtkEntry *task_add_entry;
    GtkLabel *flashcards_output;
    GtkLabel *habits_output;
    GtkEntry *habit_add_entry;
    GtkLabel *gym_output;
    GtkDrawingArea *canvas_area;
    GtkLabel *canvas_output;
    GtkLabel *bases_output;
    GtkLabel *all_pages_output;
    GtkLabel *tags_output;
    GtkDrawingArea *graph_area;
    GtkLabel *graph_output;
    GtkSearchEntry *main_search_entry;
    GtkLabel *search_output;
    GtkLabel *attachments_output;
    GtkLabel *pdf_output;
    GtkLabel *web_viewer_output;
    GtkEntry *agent_thread_entry;
    GtkEntry *agent_prompt_entry;
    GtkLabel *agents_output;
    GtkLabel *projects_output;
    GtkLabel *extensions_output;
    GtkLabel *extension_output;

    /* Settings (all 20 sections) */
    GtkListBox *settings_nav;
    GtkStack *settings_stack;
    GtkLabel *settings_title_labels[BRULION_SETTINGS_SECTION_COUNT];
    GtkLabel *settings_desc_labels[BRULION_SETTINGS_SECTION_COUNT];
    GtkLabel *settings_status_labels[BRULION_SETTINGS_SECTION_COUNT];
    GtkSwitch *theme_switch;
    GtkSwitch *vim_switch;
    GtkSwitch *focus_switch;
    GtkLabel *i18n_preview_label;

    /* Settings -> Security: App Lock (PIN) & per-note E2EE (.mdenc) */
    GtkPasswordEntry *sec_current_pin_entry;
    GtkPasswordEntry *sec_new_pin_entry;
    GtkButton *sec_set_pin_btn;
    GtkButton *sec_remove_pin_btn;
    GtkButton *sec_lock_now_btn;
    GtkLabel *sec_pin_status_label;
    GtkPasswordEntry *sec_note_password_entry;
    GtkEntry *sec_note_hint_entry;
    GtkButton *sec_encrypt_note_btn;
    GtkButton *sec_lock_note_btn;
    GtkButton *sec_unlock_note_btn;
    GtkLabel *sec_note_status_label;

    /* Active auxiliary dialog window (only one open at a time) */
    GtkWindow *active_aux_dialog;
    GtkWindow *active_palette_dialog;
    GtkWindow *active_quit_dialog;

    /* DrawingBoard Cairo stroke state */
    BrulionDrawPoint draw_points[BRULION_DRAW_MAX_POINTS];
    size_t draw_point_count;
    BrulionDrawStroke draw_strokes[BRULION_DRAW_MAX_STROKES];
    size_t draw_stroke_count;
    double draw_color_r;
    double draw_color_g;
    double draw_color_b;
    double draw_width;
    GtkDrawingArea *draw_area;
    GtkLabel *draw_status_label;

    /* Diagnostics ring text for LogsView */
    char log_buffer[8192];
    size_t log_len;

    /* Quit-guard flags */
    bool allow_next_close;
    bool quit_guard_prompted;
    bool css_loaded;
    bool seed_vault_on_activate;
    bool use_memory_session;
} BrulionAppState;

void brulion_shell_init_state(BrulionAppState *app);
void brulion_shell_build_window(AdwApplication *adw_app, BrulionAppState *app);
void brulion_shell_register_actions(AdwApplication *adw_app, BrulionAppState *app);
void brulion_shell_shutdown(BrulionAppState *app);

char *brulion_shell_resolve_config_dir(void);
char *brulion_shell_resolve_data_dir(void);
char *brulion_shell_resolve_initial_vault_path(const char *config_dir, const char *data_dir);
bool brulion_shell_save_last_vault_path(const char *config_dir, const char *vault_path, char *err_buf, size_t err_cap);
bool brulion_shell_verify_tcb(BrulionAppState *app);
bool brulion_shell_load_first_page(BrulionAppState *app);
bool brulion_shell_open_or_create_disk_vault(
    BrulionAppState *app,
    const char *vault_path,
    bool persist_last_vault,
    BrulionRpcResult *out_res,
    char *err_buf,
    size_t err_cap
);

void brulion_shell_set_a11y(GtkWidget *widget, const char *label, const char *desc);
void brulion_shell_append_log(BrulionAppState *app, const char *line);
void brulion_shell_update_status_bar(BrulionAppState *app, const char *note);
void brulion_shell_update_host_banner(BrulionAppState *app);
void brulion_shell_drain_events(BrulionAppState *app);
void brulion_shell_refresh_tree(BrulionAppState *app);

bool brulion_shell_navigate(BrulionAppState *app, const char *dest_id);
bool brulion_shell_select_settings(BrulionAppState *app, const char *section_id);
void brulion_shell_apply_theme(BrulionAppState *app, bool dark_theme);
void brulion_shell_apply_lock_state(BrulionAppState *app, bool locked);
void brulion_shell_clear_editor_buffer(BrulionAppState *app);
void brulion_shell_set_focus_mode(BrulionAppState *app, bool focus_mode);
void brulion_shell_set_vim_mode(BrulionAppState *app, bool vim_mode);
bool brulion_shell_apply_locale(BrulionAppState *app, const char *locale);
void brulion_shell_new_note(BrulionAppState *app, const char *path_or_null, const char *content_or_null);
void brulion_shell_save_active_note(BrulionAppState *app);
void brulion_shell_open_command_palette(BrulionAppState *app);
void brulion_shell_open_aux_view(BrulionAppState *app, const char *aux_id);
void brulion_shell_close_aux_view(BrulionAppState *app);
bool brulion_shell_request_close_check(BrulionAppState *app);

#endif /* BRULION_GTK_SHELL_H */

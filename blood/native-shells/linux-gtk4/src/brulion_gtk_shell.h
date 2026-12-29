/*
 * Brulion Linux Desktop Native Shell — Shared GTK4 + Libadwaita Shell State
 */

#ifndef BRULION_GTK_SHELL_H
#define BRULION_GTK_SHELL_H

#include "brulion_gtk_controller.h"
#include "views/brulion_wave3_models.h"

#include <adwaita.h>
#include <gtk/gtk.h>

#define BRULION_DRAW_MAX_POINTS 4096u
#define BRULION_DRAW_MAX_STROKES 256u
#define BRULION_GTK4_ICON_RESOURCE_PATH "/io/github/januszbit/brulion/icons"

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

typedef struct BrulionGraphNode {
    char *id;
    char *title;
    uint64_t degree;
} BrulionGraphNode;

typedef struct BrulionGraphEdge {
    char *source;
    char *target;
} BrulionGraphEdge;

typedef struct BrulionCanvasNodeItem {
    char *id;
    char *kind;
    double x;
    double y;
    double width;
    double height;
    char *label;
    char *file;
    char *url;
    char *color;
} BrulionCanvasNodeItem;

typedef struct BrulionCanvasEdgeItem {
    char *id;
    char *from_node;
    char *to_node;
    char *label;
} BrulionCanvasEdgeItem;

typedef struct BrulionFlashcardItem {
    char *id;
    char *question;
    char *answer;
    char *deck;
    char *path;
} BrulionFlashcardItem;

typedef struct BrulionBaseColumnItem {
    char *id;
    char *label;
    char *prop_key;
    bool is_formula;
    bool editable;
} BrulionBaseColumnItem;

typedef struct BrulionBaseCellItem {
    char *orig_value;
    char *value;
    bool dirty;
} BrulionBaseCellItem;

typedef struct BrulionBaseRowItem {
    char *path;
    char *title;
    char *folder;
    BrulionBaseCellItem *cells;
    size_t cell_count;
    bool is_new;
    bool pending_delete;
} BrulionBaseRowItem;

typedef struct BrulionAppState {
    BrulionGtkController ctrl;
    AdwApplication *adw_app;
    AdwApplicationWindow *window;
    GtkStack *root_stack;
    GtkWidget *window_root;
    GtkWidget *lock_cover;
    GtkLabel *lock_title_label;
    GtkLabel *lock_subtitle_label;
    GtkPasswordEntry *lock_pin_entry;
    GtkButton *lock_unlock_btn;
    GtkLabel *lock_error_label;
    bool app_locked;
    GtkWidget *rail_scroll;
    GtkWidget *rail_box;
    GtkWidget *rail_buttons[BRULION_DESTINATION_COUNT];
    GtkWidget *aux_buttons[BRULION_AUX_VIEW_COUNT];

    AdwNavigationSplitView *nav_split;
    AdwNavigationPage *sidebar_page;
    AdwNavigationPage *content_page;
    AdwOverlaySplitView *inspector_split;
    GtkWidget *inspector_box;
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
    bool inspector_is_default;
    char last_a11y_announcement[256];

    /* Core editor widgets */
    GtkTextView *editor_view;
    GtkTextBuffer *editor_buffer;
    bool suppress_editor_dirty;
    bool editor_dirty;
    bool editor_ime_preedit_active;

    /* Wave 2 interactive block outliner over the single editor_buffer source of truth */
    bool editor_outliner_mode;
    GtkWidget *editor_mode_bar;
    GtkToggleButton *editor_outliner_toggle_btn;
    GtkToggleButton *editor_source_toggle_btn;
    GtkLabel *editor_outliner_count_lbl;
    GtkButton *editor_outliner_add_btn;
    GtkLabel *outliner_error_lbl;
    GtkStack *editor_mode_stack;
    GtkWidget *outliner_scroll;
    GtkWidget *outliner_list_box;
    size_t *outliner_collapsed_blocks;
    size_t outliner_collapsed_count;
    size_t outliner_collapsed_cap;
    size_t outliner_editing_idx;
    bool outliner_suppress_toggle;
    bool outliner_suppress_rebuild;
    unsigned int outliner_rebuild_idle_id;
    char outliner_last_page_id[512];
    char outliner_status_msg[256];

    /* Destination view live readout widgets */
    GtkLabel *dest_title_labels[BRULION_DESTINATION_COUNT];
    GtkLabel *journal_output;
    GtkWidget *journal_entries_box;
    GtkEntry *journal_capture_entry;
    GtkButton *journal_capture_btn;
    GtkCalendar *calendar_widget;
    GtkLabel *calendar_output;
    GtkListBox *calendar_list;
    int calendar_selected_year;
    int calendar_selected_month;
    int calendar_selected_day;
    bool calendar_has_selection;
    GtkLabel *tasks_output;
    GtkListBox *tasks_list;
    GtkEntry *task_add_entry;
    GtkButton *task_add_btn;
    bool suppress_task_toggle;
    GtkLabel *flashcards_output;
    GtkListBox *flashcards_list;
    GtkButton *flashcards_refresh_btn;
    GtkWidget *flashcards_review_card;
    GtkLabel *flashcards_deck_label;
    GtkLabel *flashcards_question_label;
    GtkLabel *flashcards_answer_label;
    GtkButton *flashcards_open_note_btn;
    GtkButton *flashcards_flip_btn;
    GtkWidget *flashcards_rating_box;
    GtkButton *flashcards_rate_btns[4];
    GtkLabel *flashcards_error_label;
    BrulionFlashcardItem *flashcard_items;
    size_t flashcard_count;
    size_t flashcard_active_idx;
    bool flashcard_revealed;
    GtkLabel *habits_output;
    GtkListBox *habits_list;
    GtkEntry *habit_add_entry;
    GtkButton *habit_add_btn;
    GtkEntry *habit_date_entry;
    GtkLabel *habits_error_label;
    bool suppress_habit_toggle;
    unsigned int habits_refresh_idle_id;
    GtkLabel *gym_output;
    GtkListBox *gym_list;
    GtkButton *gym_refresh_btn;
    GtkEntry *gym_exercise_entry;
    GtkEntry *gym_weight_entry;
    GtkEntry *gym_reps_entry;
    GtkEntry *gym_sets_entry;
    GtkDropDown *gym_unit_combo;
    GtkButton *gym_log_set_btn;
    GtkEntry *gym_plan_entry;
    GtkEntry *gym_plan_exercises_entry;
    GtkButton *gym_start_plan_btn;
    GtkLabel *gym_error_label;
    GtkDrawingArea *canvas_area;
    GtkLabel *canvas_output;
    GtkListBox *canvas_list;
    char canvas_active_path[512];
    char canvas_expected_hash[32];
    size_t canvas_board_count;
    BrulionCanvasNodeItem *canvas_nodes;
    size_t canvas_node_count;
    BrulionCanvasEdgeItem *canvas_edges;
    size_t canvas_edge_count;
    BrulionViewportState canvas_vp;
    char canvas_selected_node_id[128];
    bool canvas_dirty;
    bool canvas_dragging_node;
    double canvas_drag_last_x;
    double canvas_drag_last_y;
    GtkLabel *canvas_viewport_label;
    GtkLabel *canvas_error_label;
    GtkButton *canvas_zoom_in_btn;
    GtkButton *canvas_zoom_out_btn;
    GtkButton *canvas_reset_btn;
    GtkButton *canvas_open_note_btn;
    GtkButton *canvas_save_btn;
    GtkDropDown *canvas_node_kind_combo;
    GtkEntry *canvas_node_label_entry;
    GtkButton *canvas_add_node_btn;
    GtkButton *canvas_delete_node_btn;
    GtkEntry *canvas_edge_from_entry;
    GtkEntry *canvas_edge_to_entry;
    GtkEntry *canvas_edge_label_entry;
    GtkButton *canvas_add_edge_btn;
    GtkButton *canvas_delete_edge_btn;
    GtkLabel *bases_output;
    GtkListBox *bases_list;
    GtkLabel *bases_detail;
    char bases_active_path[512];
    char bases_expected_hash[32];
    BrulionBaseColumnItem *bases_columns;
    size_t bases_col_count;
    BrulionBaseRowItem *bases_rows;
    size_t bases_row_count;
    int bases_sort_col;
    bool bases_sort_desc;
    bool bases_dirty;
    bool bases_yaml_dirty;
    bool suppress_bases_edit;
    bool bases_last_save_failed;
    unsigned int bases_rebuild_idle_id;
    GtkSearchEntry *bases_filter_entry;
    GtkDropDown *bases_sort_combo;
    GtkButton *bases_sort_dir_btn;
    GtkEntry *bases_new_row_entry;
    GtkButton *bases_add_row_btn;
    GtkButton *bases_save_btn;
    GtkGrid *bases_table_grid;
    GtkLabel *bases_error_label;
    GtkExpander *bases_yaml_expander;
    GtkTextView *bases_yaml_view;
    GtkTextBuffer *bases_yaml_buffer;
    GtkButton *bases_yaml_save_btn;
    GtkLabel *all_pages_output;
    GtkListBox *all_pages_list;
    GtkLabel *tags_output;
    GtkListBox *tags_list;
    GtkDrawingArea *graph_area;
    GtkLabel *graph_output;
    GtkListBox *graph_list;
    BrulionGraphNode *graph_nodes;
    size_t graph_node_count;
    BrulionGraphEdge *graph_edges;
    size_t graph_edge_count;
    BrulionViewportState graph_vp;
    char graph_selected_node_id[512];
    double graph_drag_last_x;
    double graph_drag_last_y;
    GtkLabel *graph_viewport_label;
    GtkButton *graph_zoom_in_btn;
    GtkButton *graph_zoom_out_btn;
    GtkButton *graph_reset_btn;
    GtkButton *graph_open_note_btn;
    GtkSearchEntry *main_search_entry;
    GtkLabel *search_output;
    GtkListBox *search_results_list;
    GtkLabel *attachments_output;
    GtkListBox *attachments_list;
    GtkLabel *pdf_output;
    GtkListBox *pdf_list;
    char pdf_active_path[512];
    uint32_t pdf_current_page;
    uint32_t pdf_current_dpi;
    GtkButton *pdf_prev_btn;
    GtkLabel *pdf_page_label;
    GtkButton *pdf_next_btn;
    GtkDropDown *pdf_zoom_combo;
    GtkButton *pdf_render_btn;
    GtkLabel *pdf_status_label;
    GtkPicture *pdf_picture;
    GtkWidget *pdf_preview_scroll;
    GtkLabel *web_viewer_output;
    GtkListBox *web_viewer_list;
    GtkEntry *agent_thread_entry;
    GtkEntry *agent_prompt_entry;
    GtkButton *agent_send_btn;
    GtkLabel *agents_output;
    GtkListBox *agents_list;
    GtkButton *projects_probe_btn;
    GtkLabel *projects_output;
    GtkListBox *projects_list;

    /* Wave 3 Code mode: structured unified git-diff viewer & host-wired PTY panel */
    GtkEntry *code_repo_entry;
    GtkButton *code_diff_load_btn;
    GtkCheckButton *code_diff_staged_check;
    GtkLabel *code_diff_status_label;
    GtkLabel *code_diff_error_label;
    GtkListBox *code_diff_files_list;
    GtkWidget *code_diff_lines_box;
    BrulionDiffDoc code_diff_doc;
    size_t code_diff_selected_file;

    GtkEntry *code_pty_cwd_entry;
    GtkButton *code_pty_open_btn;
    GtkButton *code_pty_close_btn;
    GtkButton *code_pty_read_btn;
    GtkButton *code_pty_resize_btn;
    GtkEntry *code_pty_input_entry;
    GtkButton *code_pty_send_btn;
    GtkLabel *code_pty_status_label;
    GtkLabel *code_pty_error_label;
    GtkTextView *code_pty_output_view;
    GtkTextBuffer *code_pty_output_buffer;
    char code_pty_session_id[128];
    bool code_pty_open;
    int code_pty_cols;
    int code_pty_rows;

    GtkLabel *extensions_output;
    GtkListBox *extensions_list;
    GtkLabel *extension_output;
    GtkListBox *extension_list;

    /* Wave 3 Declarative Extension ViewTree renderer */
    GtkEntry *ext_id_entry;
    GtkEntry *ext_view_id_entry;
    GtkButton *ext_render_btn;
    GtkLabel *ext_viewtree_title_label;
    GtkLabel *ext_viewtree_status_label;
    GtkLabel *ext_viewtree_error_label;
    GtkWidget *ext_viewtree_container;
    char ext_active_id[128];
    char ext_active_view_id[128];
    size_t ext_viewtree_rendered_nodes;
    char ext_last_command_id[128];
    char ext_last_command_result[512];

    /* Settings (all 20 sections) */
    GtkListBox *settings_nav;
    GtkListBoxRow *settings_rows[BRULION_SETTINGS_SECTION_COUNT];
    GtkLabel *settings_row_labels[BRULION_SETTINGS_SECTION_COUNT];
    GtkStack *settings_stack;
    GtkLabel *settings_title_labels[BRULION_SETTINGS_SECTION_COUNT];
    GtkLabel *settings_desc_labels[BRULION_SETTINGS_SECTION_COUNT];
    GtkLabel *settings_status_labels[BRULION_SETTINGS_SECTION_COUNT];
    bool settings_status_is_default[BRULION_SETTINGS_SECTION_COUNT];
    GtkLabel *settings_android_info_label;
    GtkLabel *settings_theme_label;
    GtkLabel *settings_vim_label;
    GtkLabel *settings_focus_label;
    GtkSwitch *theme_switch;
    GtkSwitch *vim_switch;
    GtkSwitch *focus_switch;
    GtkButton *lang_buttons[3];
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

    /* DrawingBoard Cairo stroke state (legacy + Wave 3 Excalidraw vector document) */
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
    BrulionDrawDoc draw_doc;
    BrulionDrawTool draw_tool;
    char draw_stroke_hex[16];
    char draw_fill_hex[16];
    bool draw_shape_dragging;
    double draw_drag_start_x;
    double draw_drag_start_y;
    double draw_drag_cur_x;
    double draw_drag_cur_y;
    double draw_move_last_x;
    double draw_move_last_y;
    BrulionDrawVecPoint *draw_live_pts;
    size_t draw_live_pt_count;
    size_t draw_live_pt_cap;
    GtkWidget *draw_tool_btns[7];
    GtkEntry *draw_text_entry;
    GtkEntry *draw_path_entry;
    GtkButton *draw_undo_btn;
    GtkButton *draw_redo_btn;
    GtkButton *draw_delete_btn;
    GtkButton *draw_load_btn;
    GtkButton *draw_export_excalidraw_btn;
    GtkButton *draw_import_excalidraw_btn;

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
void brulion_shell_register_icons(GdkDisplay *display);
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
void brulion_shell_set_a11y_labelled_by(GtkWidget *widget, GtkWidget *label_widget);
void brulion_shell_set_a11y_described_by(GtkWidget *widget, GtkWidget *desc_widget);
void brulion_shell_set_a11y_controls(GtkWidget *widget, GtkWidget *controlled_widget);
void brulion_shell_set_a11y_has_popup(GtkWidget *widget, bool has_popup);
void brulion_shell_set_a11y_pressed(GtkWidget *widget, bool pressed);
void brulion_shell_set_a11y_expanded(GtkWidget *widget, bool expanded);
void brulion_shell_set_a11y_selected(GtkWidget *widget, bool selected);
void brulion_shell_set_a11y_busy(GtkWidget *widget, bool busy);
void brulion_shell_announce(BrulionAppState *app, const char *message, bool assertive);
void brulion_shell_configure_editable_ime(
    GtkWidget *widget,
    GtkInputPurpose purpose,
    GtkInputHints hints
);
bool brulion_shell_is_editor_composing(const BrulionAppState *app);
void brulion_shell_append_log(BrulionAppState *app, const char *line);
void brulion_shell_update_status_bar(BrulionAppState *app, const char *note);
void brulion_shell_update_host_banner(BrulionAppState *app);
void brulion_shell_drain_events(BrulionAppState *app);
void brulion_shell_refresh_tree(BrulionAppState *app);
bool brulion_shell_open_page(BrulionAppState *app, const char *page_id);
void brulion_shell_reload_active_page_if_clean(BrulionAppState *app);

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

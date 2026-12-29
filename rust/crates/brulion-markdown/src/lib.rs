//! Brulion's Markdown dialect — the Rust side of `src/core/markdown` (docs/SYNTAX.md is the source
//! of truth; the dialect does not change). Text is UTF-8 and every position is a byte offset
//! (R5); nothing here reads the clock (callers pass `today` / `now`) or does I/O.
//!
//! | Module (C++ header) | API |
//! |---|---|
//! | [`types`] (`types.h`) | [`ParsedNote`], [`Block`], [`Task`], [`Reminder`], [`Link`], [`Heading`], [`SharedText`], [`VaultConfig`], [`NoteMode`] |
//! | [`value`] (`QVariant`) | [`Value`], [`qt_number`] |
//! | [`lines`] (`lines_p.h`) | indentation, masking (inline code, comments), fences, quotes, `%%comments%%`, `safe_decode` |
//! | [`tasks`] (`tasks.h`) | checkbox and keyword markers, statuses, `tasks:: ignore` |
//! | [`tokens`] (`tokens.h`, `tokens_p.h`) | [`Token`], [`TokenKind`], [`find_tokens`], [`strip_tokens`], [`recurrence_of`], [`parse_logseq_timestamp`], [`block_id_at_end`], [`standalone_block_id`], [`is_valid_block_id`], [`format_reminder_token`], [`reminder_chip_label`], the signifiers (`tokens::DUE` …), [`tokens::priority_emoji`], [`tokens::remove_ranges`] |
//! | [`journal`] (`journal.h`) | [`journal_path_for_date`], [`journal_date_from_path`], [`journal_date_from_link_target`] |
//! | [`blockprops`] (`blockprops.h`) | [`set_block_property`], [`block_property_text`], [`is_block_property_key`] |
//! | [`cloze`] (`cloze.h`) | [`ClozeSpan`], [`find_clozes`] |
//! | [`encrypted`] (`encrypted.h`) | [`EncryptedSpan`], [`EncryptedVersion`], [`find_encrypted_fragments`], [`encrypted_fragment_at`], [`encrypted_fragment_text`], [`mask_encrypted_fragments`], [`replace_encrypted_fragments`], [`is_encrypted_note_path`] … |
//! | [`frontmatter`] (`frontmatter.h`, `frontmatter_p.h`) | [`find_frontmatter`], [`parse_frontmatter`], [`parse_yaml`], [`stringify_yaml`], [`set_frontmatter_value`], [`remove_frontmatter_value`]; the YAML subset |
//! | [`properties`] (`properties.h`) | [`match_property_line`], [`parse_property_value`], [`frontmatter_properties`], [`names_from`], [`frontmatter_get`], [`unique_case_insensitive`] |
//! | [`math`] (`math.h`: `findMathSpans`) | [`MathSpan`], [`find_math_spans`] |
//! | [`mathrender`] (`math.h`: `renderMath`) | [`render_math`]: a formula's LaTeX as escaped Qt rich text |
//! | [`inlineexpr`] (`inlineexpr.h`) | [`InlineExpression`], [`find_inline_expressions`], [`replace_inline_expressions`], [`escaped_markdown_text`] |
//! | [`highlight`] (`highlight.h`) | [`HighlightColor`] palette, [`mark_tag_at`], [`find_mark_pairs`], [`find_highlights`], [`set_highlight`] |
//! | [`macros`] (`macros.h`) | [`find_macros`], [`macro_arguments`], [`is_macro_name`], [`MacroView`], [`parse_view_block`], [`find_macros_in_note`], [`replace_macros`], [`macro_markdown`] |
//! | [`templates`] (`templates.h`) | [`apply_template`] with [`TemplateVars`], [`format_date_time`] (Qt's date-time formats) |
//! | [`renderedtext`] (`renderedtext.h`) | [`RenderedText`], [`rendered_text_from_html`], [`runs_to_html`], [`TracedHtml`] |
//! | [`inlines`] (`inline.h`, `inline_p.h`) | [`extract_inline`], [`find_tags`], [`tag_syntax`], [`unique_tags`], [`markdown_destination`], [`link_path_parts`]; the lexer [`inlines::lex_inline`] |
//! | [`tagstyle`] (`tagstyle.h`) | [`TagStyle`], [`tag_style_of`] |
//! | [`structure`] (`structure_p.h`) | the block structure parser (internal): [`structure::parse_structure`], [`structure::Structure`], [`structure::Node`], [`structure::node_at_line`], [`structure::pre_order`], the line scanners (`match_list_marker`, `is_thematic_break`, `match_atx_heading`, `setext_level`, `quote_marker_length`, `match_callout_header`, `is_table_start`, `is_property_line`) |
//! | [`parse`] (`parse.h`, `parse_p.h`) | [`parse_note`], [`parse_note_shared`], [`parse_note_with`] with [`ParseOptions`], [`block_at_line`], [`PARSER_VERSION`], [`NoteTag`], [`TagForm`] |
//! | [`notetags`] (`notetags.cpp`) | [`find_note_tags`]; internal [`notetags::property_tag_items`], [`notetags::frontmatter_tag_items`] |
//! | [`logbook`] (`logbook.h`) | [`Logbook`], [`ClockEntry`], [`StatusChange`], [`read_logbook_in`], [`clocked_seconds`], [`clocked_seconds_by_day`], the formats, [`start_task_clock`], [`stop_task_clock`], [`log_status_change`], [`task_logbook`], [`task_block_line`], [`set_task_status_logged`], [`toggle_task_logged`] with [`StatusLogOptions`] |
//! | [`pagelook`] (`pagelook.h`) | [`PageIcon`], [`PageCover`], [`page_look`], [`parse_page_icon`], [`parse_page_cover`], [`parse_cover_position`] and the values written |
//! | [`linkformat`] (`linkformat.h`) | [`heading_fragment`], [`heading_key`], [`heading_matches`], [`find_heading`], [`unique_heading_fragment`], [`ReferenceKind`], [`format_reference`], [`pdf_fragment_page`] |
//! | [`noteoptions`] (`noteoptions.h`) | [`NoteOption`], [`NoteTextWidth`], [`NoteOptions`], [`note_options`], [`parse_note_flag`], [`parse_note_text_width`], the option and width names |
//! | [`tokenedit`] (`tokenedit.h`; not `editBlockToken` / `setBlockToken`) | [`replace_token_range`], [`set_first_line_token`], [`token_at`], [`date_token_at`], [`set_token_date`], [`set_reminder_alarm`], [`shifted_spec`], [`recurrence_prefix`], [`set_recurrence_at`], [`set_block_recurrence`], [`block_recurrence`], [`block_priority`], [`priority_name`], [`set_priority_at`], [`set_block_priority`], [`journal_link_at`], [`set_journal_link_date`], [`apply_token_action`], [`TokenRef`], [`token_ref_at`], [`find_token_ref`] |
//! | [`edit`] (`edit.h`) | [`set_task_status`], [`toggle_task`], [`remove_task_marker`], [`ensure_block_id`] / [`ensure_block_id_with`] → [`EnsuredBlockId`], [`generate_block_id`], [`list_item_range`] → [`TextRange`] |
//! | [`taskdeps`] (`taskdeps.h`) | [`is_valid_task_id`], [`generate_task_id`], [`set_task_id`], [`add_task_dependency`], [`remove_task_dependency`], [`SubtaskProgress`], [`subtask_progress`] |
//! | [`rename`] (`rename.h`) | [`rename_links`], [`rename_tags`], [`tags_to_rename`], [`retarget_links`] with [`LinkEdit`], [`retarget_tags`], [`TagFilter`] |
//! | [`inlinerenderer`] (`inlinerenderer.h`) | [`InlineRenderer`] (render, render_block, traced, runs, `link_url_at`, `with_hovered_link`, `with_find_highlight`), [`RenderContext`], [`Palette`], [`ChipColors`], [`TaskDependencyView`], [`InlineQueryView`], [`journal_link_title`], [`link_part_url`], [`parse_link_part_url`], [`task_time_label`], [`task_chips_html`]; HTML byte for byte the C++'s, href ranges in UTF-16 units |
//! | [`blockclipboard`] (`blockclipboard.h`: `stripInlineMarkup` only) | [`strip_inline_markup`] |
//! | [`notemode`] (`notemode.h`) | [`NoteModeSource`], [`ResolvedNoteMode`], [`resolve_note_mode`], [`frontmatter_note_mode`], [`heuristic_note_mode`], [`set_note_mode_key`], [`with_note_mode_choice`], [`note_mode_name`], [`parse_note_mode`], [`NOTE_MODE_KEY`] |
//! | [`pageprops`] (`pageprops.h`) | [`PropertyType`], [`PropertySource`], [`infer_property_type`], [`property_value_texts`], [`read_page_properties`] → [`PageProperties`] / [`PageProperty`] / [`PagePropertyBlock`], the verified edits [`set_page_property`], [`add_page_property`], [`remove_page_property`], [`rename_page_property`], [`add_page_list_item`], [`remove_page_list_item`] → [`PropertyEditResult`], [`page_list_items`], [`convert_property_value`], [`parse_number_input`], [`check_property_key`], [`clean_list_item`], the names |
//! | [`versions`] | [`merge_note_versions`], [`join_versions`]: two versions of a note kept in one |
//! | [`tokenedit`] (`tokenedit.h`) | [`replace_token_range`], [`set_first_line_token`], [`token_at`], [`date_token_at`], [`set_token_date`], [`set_reminder_alarm`], [`shifted_spec`], [`recurrence_prefix`], [`set_recurrence_at`], [`set_block_recurrence`], [`block_recurrence`], [`block_priority`], [`priority_name`], [`set_priority_at`], [`set_block_priority`], [`journal_link_at`], [`set_journal_link_date`], [`apply_token_action`], [`TokenRef`], [`token_ref_at`], [`find_token_ref`], [`edit_block_token`], [`set_block_token`] |
//! | [`blockdocument`] (`blockdocument.h`; not `toggleTask` / `setTaskStatus` / `ensureBlockId`: they need `edit.h`) | [`BlockDocument`], [`BlockEntry`], [`EditResult`], [`BlockChange`], [`RowRange`], [`BlankBlock`], [`BlockIdResult`], [`Version`], [`Delta`], [`Locator`], [`fenced_code`] |
//! | [`blockclipboard`] (`blockclipboard.h`) | [`top_rows`], [`blocks_markdown`], [`blocks_plain_text`] with [`PlainTextOptions`], [`strip_inline_markup`], [`without_block_ids`], [`block_ids_of`] |
//!
//! # Differences from the C++ (pinned by tests)
//!
//! * Positions are UTF-8 byte offsets (R5); counts the C++ makes in UTF-16 units (limits,
//!   columns) are kept in UTF-16 units.
//! * A masked multi-byte character becomes one space per byte (the C++: per UTF-16 unit).
//! * `-1` / null / invalid values of the C++ are `None`.
//! * Maps (`QMap`) are `BTreeMap`s ordered by UTF-8 bytes; `QMap` orders by UTF-16 units, which
//!   differs only between characters U+E000…U+FFFF and astral ones at the same position.
//! * Lone surrogates cannot reach Rust (a facade gives U+FFFD).
//! * Local wall-clock times of `:LOGBOOK:` clocks are measured in a [`jiff::tz::TimeZone`] the
//!   caller passes ([`parse_note`]'s, [`ParseOptions::time_zone`], [`read_logbook_in`]'s), where
//!   the C++ reads the process's local zone: the crate reads nothing of its environment (R7).
//! * The InlineRenderer's output is the C++'s byte for byte; its `reminder:` / `date:` / `recur:` /
//!   `prio:` / `day:` / `macro:` / `encrypted:` hrefs keep the C++'s UTF-16 ranges (the HTML is
//!   the same), which a consumer converts with `brulion-text-offsets`.
//! * The C++'s `TaskList` is a `Vec<Arc<Task>>` shared with the blocks; `internedString` is gone.
//!
//! Each module lists its own differences; the notable ones: a 🔁 rule that does not parse and runs
//! over masked multi-byte text keeps one space per byte ([`parse`]); token shifts that leave the
//! years 1–9999 change nothing where `QDate` writes `-0001-12-29` ([`tokenedit`]); a multi-line
//! `%%comment%%` opening in a line's indentation, where the C++ slices past the line and asserts,
//! gives a defined result ([`edit`]); the template letter `t` (time zone) writes nothing
//! ([`templates`]); a macro argument cut at its UTF-16 limit never splits a surrogate pair
//! ([`macros`]); atoms of the renderer with exactly the same range keep the first found, where the
//! C++'s unstable sort depends on the standard library ([`inlinerenderer`]); [`pagelook`]'s web
//! URL check approximates Qt's UTS #46 host rules; `Delta::size` counts bytes ([`blockdocument`]).

#![forbid(unsafe_code)]

pub mod blockclipboard;
pub mod blockdocument;
pub mod blockprops;
pub mod cloze;
pub mod edit;
pub mod encrypted;
pub mod footnotes;
pub mod frontmatter;
pub mod highlight;
pub mod inlineexpr;
pub mod inlinerenderer;
pub mod inlines;
pub mod journal;
pub mod lines;
pub mod linkformat;
pub mod logbook;
pub mod macros;
pub mod math;
pub mod mathrender;
pub mod mediaembed;
pub mod notemode;
pub mod noteoptions;
pub mod notetags;
pub mod pagelook;
pub mod pageprops;
pub mod parse;
pub mod properties;
pub mod rename;
pub mod socialembed;
pub mod structure;
pub mod tagstyle;
pub mod taskdeps;
pub mod tasks;
pub mod tokenedit;
pub mod tokens;
pub mod types;
pub mod value;
pub mod versions;
pub mod xembed;
pub mod youtubeembed;

pub use blockclipboard::{
    PlainTextOptions, block_ids_of, blocks_markdown, blocks_plain_text, strip_inline_markup,
    top_rows, without_block_ids,
};
pub use blockdocument::{
    BlankBlock, BlockChange, BlockChangeType, BlockDocument, BlockEntry, BlockIdResult, Delta,
    EditResult, Locator, RowRange, Version, fenced_code,
};
pub use blockprops::{block_property_text, is_block_property_key, set_block_property};
pub use cloze::{ClozeSpan, find_clozes};
pub use edit::{
    EnsuredBlockId, TextRange, ensure_block_id, ensure_block_id_with, generate_block_id,
    list_item_range, remove_task_marker, set_task_status, toggle_task,
};
pub use encrypted::{
    ENCRYPTED_HINT_MARK, ENCRYPTED_ICON, ENCRYPTED_NOTE_EXTENSION, EncryptedSpan, EncryptedVersion,
    encrypted_fragment_at, encrypted_fragment_text, find_encrypted_fragments,
    is_encrypted_note_path, is_valid_encrypted_hint, mask_encrypted_fragments,
    may_contain_encrypted, replace_encrypted_fragments,
};
pub use footnotes::{
    FootnoteDef, FootnoteRef, FootnotesDocument, match_footnote_definition_line, parse_footnotes,
};
pub use frontmatter::{
    FrontmatterBlock, FrontmatterResult, find_frontmatter, parse_frontmatter, parse_yaml,
    parse_yaml_with_keys, remove_frontmatter_value, set_frontmatter_value, stringify_frontmatter,
    stringify_yaml,
};
pub use inlineexpr::{
    InlineExpression, escaped_markdown_text, find_inline_expressions, replace_inline_expressions,
};
pub use inlinerenderer::{
    ChipColors, INLINE_CALC_ERROR, InlineQueryView, InlineRenderer, LinkPartUrl, Palette,
    RenderContext, TaskDependencyView, journal_link_title, link_part_url, parse_link_part_url,
    task_chips_html, task_time_label,
};
pub use inlines::{
    EmbedDimensions, InlineScan, LinkPartTarget, LinkPartTargetKind, LinkPathPart,
    MAX_LINK_PATH_PARTS, MarkdownDestination, PdfFragment, TagSpan, extract_inline, find_tags,
    link_path_parts, markdown_destination, parse_embed_size, parse_pdf_fragment, tag_syntax,
    unique_tags,
};
pub use journal::{journal_date_from_link_target, journal_date_from_path, journal_path_for_date};
pub use lines::mask_inline_code;
pub use linkformat::{
    MAX_PDF_FRAGMENT_PAGE, ReferenceKind, find_heading, format_reference, heading_fragment,
    heading_key, heading_matches, pdf_fragment_page, unique_heading_fragment,
};
pub use logbook::{
    ClockEntry, Logbook, MAX_CLOCK_SECONDS, StatusChange, StatusLogOptions, clocked_seconds,
    clocked_seconds_by_day, format_clock_duration, format_clock_line, format_clock_timestamp,
    format_spent_time, format_status_change, log_status_change, read_logbook_in,
    set_task_status_logged, start_task_clock, stop_task_clock, task_block_line, task_logbook,
    toggle_task_logged,
};
pub use math::{MathSpan, find_math_spans};
pub use mathrender::render_math;
pub use mediaembed::{
    MediaEmbed, MediaEmbedProvider, MediaEmbedSourceKind, MediaEmbedUrl, is_loom_url,
    is_media_embed_url, is_soundcloud_url, is_spotify_url, is_vimeo_url, parse_loom_url,
    parse_media_embed, parse_media_embed_html, parse_media_embed_macro,
    parse_media_embed_markdown_image, parse_media_embed_url, parse_soundcloud_url,
    parse_spotify_url, parse_vimeo_url,
};
pub use notemode::{
    NOTE_MODE_KEY, NoteModeSource, ResolvedNoteMode, frontmatter_note_mode, heuristic_note_mode,
    note_mode_name, parse_note_mode, resolve_note_mode, set_note_mode_key, with_note_mode_choice,
};
pub use noteoptions::{
    NoteOption, NoteOptions, NoteTextWidth, note_option_key, note_option_keys, note_option_name,
    note_options, note_text_width_from_name, note_text_width_name, note_text_width_pixels,
    note_text_width_value, parse_note_flag, parse_note_option_name, parse_note_text_width,
};
pub use notetags::find_note_tags;
pub use pagelook::{
    PageCover, PageCoverKind, PageIcon, PageIconKind, PageLook, cover_position_value,
    page_cover_value, page_icon_value, page_look, parse_cover_position, parse_page_cover,
    parse_page_icon,
};
pub use pageprops::{
    PageProperties, PageProperty, PagePropertyBlock, PropertyEditResult, PropertyEditStatus,
    PropertySource, PropertyType, add_page_list_item, add_page_property, check_property_key,
    clean_list_item, convert_property_value, fixed_property_type, infer_property_type,
    page_list_items, parse_number_input, parse_property_source, parse_property_type,
    property_edit_status_name, property_source_name, property_type_name, property_value_texts,
    read_page_properties, remove_page_list_item, remove_page_property, rename_page_property,
    set_page_property,
};
pub use parse::{
    NoteTag, PARSER_VERSION, ParseOptions, TagForm, block_at_line, parse_note, parse_note_shared,
    parse_note_with,
};
pub use properties::{
    PropertyLine, frontmatter_get, frontmatter_properties, match_property_line, names_from,
    parse_property_value, unique_case_insensitive,
};
pub use rename::{
    LinkEdit, NO_RANGE, TagFilter, rename_links, rename_tags, retarget_links, retarget_tags,
    tags_to_rename,
};
pub use socialembed::{
    SocialEmbed, SocialEmbedProvider, SocialEmbedRun, SocialEmbedSourceKind, SocialEmbedUrl,
    is_bluesky_embed_blockquote_open, is_bluesky_embed_script_line, is_bluesky_url, is_codepen_url,
    is_figma_url, is_reddit_embed_blockquote_open, is_reddit_embed_script_line, is_reddit_url,
    is_social_embed_url, parse_bluesky_url, parse_codepen_url, parse_figma_url, parse_reddit_url,
    parse_social_embed, parse_social_embed_html, parse_social_embed_markdown_image,
    parse_social_embed_url,
};
pub use tagstyle::{TagStyle, TagStyles, tag_style_of};
pub use taskdeps::{
    SubtaskProgress, add_task_dependency, generate_task_id, is_valid_task_id,
    remove_task_dependency, set_task_id, subtask_progress,
};
pub use tasks::*;
pub use tokenedit::{
    JournalLinkMatch, TokenEditContext, TokenRef, apply_token_action, block_priority,
    block_recurrence, date_token_at, edit_block_token, find_first_line_token, find_token_ref,
    journal_link_at, priority_from_name, priority_name, recurrence_prefix, replace_token_range,
    set_block_priority, set_block_recurrence, set_block_token, set_first_line_token,
    set_journal_link_date, set_priority_at, set_recurrence_at, set_reminder_alarm, set_token_date,
    shifted_spec, token_at, token_ref_at,
};
pub use tokens::{
    BlockIdMatch, LogseqTimestamp, Token, TokenKind, block_id_at_end, find_tokens,
    format_reminder_token, is_valid_block_id, parse_logseq_timestamp, recurrence_of,
    reminder_chip_label, standalone_block_id, strip_tokens,
};
pub mod renderedtext;
pub mod templates;

pub use highlight::*;
pub use macros::*;
pub use renderedtext::*;
pub use templates::*;
pub use types::*;
pub use value::{Value, qt_number};
pub use versions::{join_versions, merge_note_versions};
pub use xembed::{
    XEmbedRun, XEmbedSourceKind, XPostEmbed, XPostUrl, is_x_embed_blockquote_open, is_x_post_url,
    is_x_widgets_script_line, parse_x_embed, parse_x_embed_html, parse_x_embed_markdown_image,
    parse_x_post_url,
};
pub use youtubeembed::{
    YouTubeEmbed, YouTubeEmbedSourceKind, YouTubeUrl, format_youtube_timestamp, is_youtube_url,
    parse_youtube_embed, parse_youtube_embed_html, parse_youtube_embed_macro,
    parse_youtube_embed_markdown_image, parse_youtube_timestamp, parse_youtube_url,
};

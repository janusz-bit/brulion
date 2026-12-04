//! [`SuggestionModel`] — the items of the editor's autocomplete popup (`suggestionmodel.h`,
//! docs/UI.md "Autocomplete popup"):
//!
//! * pages `[[` — "create page" last when no page or alias has the typed name (on top of `limit`
//!   pages, so it is always in the list), after [`EditorHost::suggest_pages`];
//! * blocks `((` — [`EditorHost::suggest_blocks`] (ids are created when one is accepted);
//! * tags `#` — [`EditorHost::suggest_tags`]: tags in use, then pages (a tag names a page);
//! * slash `/` — the slash commands (Polish, English and German names, diacritic-insensitive
//!   filter), all of them in their menu order (`limit` caps the others), the extensions' slash
//!   items ([`SlashContribution`], ranked among the commands) and their views ("View: …");
//! * date, after `📅 ⏳ 🛫 ⏰ ⏰!` or `@` — natural-language dates offered as canonical
//!   "YYYY-MM-DD[ HH:mm]" values; `@` also offers the journal page link and a reminder;
//! * templates — [`EditorHost::templates`] (for the "Template…" command);
//! * macros `{{` — [`EditorHost::suggest_macros`].
//!
//! [`SuggestionModel::detect`] gives the trigger at the caret; [`SuggestionModel::set_trigger`]
//! sets mode, filter and token from it in one go; [`SuggestionModel::get`] returns a row
//! ([`SuggestionItem`]: the C++'s roles as fields). [`SuggestionModel::default_index`] is the row
//! Enter/Tab takes before the arrows move: the first.
//!
//! The rows change as a whole: [`SuggestionEvent::Reset`] (the C++'s model reset), then
//! [`SuggestionEvent::CountChanged`] and [`SuggestionEvent::DefaultIndexChanged`] when they did.
//!
//! # Where it matches Qt on purpose
//!
//! * A block's text is cut at 90 UTF-16 units (89 and "…"), as the C++ counted.
//! * Texts are the C++'s English sources through a [`Translate`] function (`%n`, `%1` filled in
//!   after it).
//!
//! # Differences
//!
//! * Without a fixed clock ([`SuggestionModel::set_now`]) the time is the host's
//!   ([`EditorHost::now`], R7; without a host 2000-01-01 00:00, as the controller's); natural
//!   dates are read in [`SuggestionModel::set_time_zone`]'s zone (UTC by default).
//! * The commands this build cannot run (the C++'s global `setUnavailableSlashCommands`) are
//!   [`SuggestionModel::set_unavailable_slash_commands`].
//! * Items are typed: a row's `line` is -1 where it has none, `extension` and `item_id` are ""
//!   except on an extension's slash item (the C++'s map had no such keys).

use std::rc::Rc;

use brulion_dates::{DateSpec, QtLocale, UiLocale};
use jiff::civil::DateTime;

use crate::blockmargin::{Translate, english};
use crate::blocktext::{self, CompletionTrigger};
use crate::host::{EditorHost, HostEvent};

/// A row of the popup (the C++'s roles: title, subtitle, icon, insertText, kind, hint, command,
/// path, line, blockId; an extension's slash item also extension and itemId).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SuggestionItem {
    /// "page" | "alias" | "create" | "block" | "tag" | "command" | "date" | "journal" |
    /// "reminder" | "template" | "macro".
    pub kind: String,
    pub title: String,
    pub subtitle: String,
    pub icon: String,
    pub insert_text: String,
    /// Syntax preview, right-aligned.
    pub hint: String,
    /// The slash command's id ("ext:<extension>/<id>" for an extension's item, "view:<source>"
    /// for an extension's view).
    pub command: String,
    pub path: String,
    /// -1: none.
    pub line: isize,
    pub block_id: String,
    pub extension: String,
    pub item_id: String,
}

fn item(kind: &str, title: &str, subtitle: &str, icon: &str, insert_text: &str) -> SuggestionItem {
    SuggestionItem {
        kind: kind.to_owned(),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        icon: icon.to_owned(),
        insert_text: insert_text.to_owned(),
        line: -1,
        ..SuggestionItem::default()
    }
}

/// An extension's item of the slash menu (`brulion.app.contribute("slash", …)`, a row of
/// `WorkspaceExtensions::contributions("slash")`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SlashContribution {
    pub extension: String,
    /// The extension's title.
    pub title: String,
    pub id: String,
    pub label: String,
    pub icon: String,
    /// The Markdown to insert ("" for an item that runs a command).
    pub insert: String,
}

/// The signals of [`SuggestionModel`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestionEvent {
    HostChanged,
    ModeChanged,
    FilterChanged,
    TokenChanged,
    LocaleChanged,
    NowChanged,
    CurrentPathChanged,
    LimitChanged,
    ExtensionItemsChanged,
    /// The rows were replaced (`modelReset`).
    Reset,
    CountChanged,
    DefaultIndexChanged,
}

/// The popup's rows (see the module docs).
pub struct SuggestionModel {
    host: Option<Rc<dyn EditorHost>>,
    mode: String,
    filter: String,
    token: String,
    locale: UiLocale,
    fixed_now: String,
    current_path: String,
    limit: usize,
    extension_items: Vec<SlashContribution>,
    unavailable: Vec<String>,
    items: Vec<SuggestionItem>,
    default_index: usize,
    time_zone: jiff::tz::TimeZone,
    translate: Translate<'static>,
    events: Vec<SuggestionEvent>,
}

impl std::fmt::Debug for SuggestionModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SuggestionModel")
            .field("mode", &self.mode)
            .field("filter", &self.filter)
            .field("items", &self.items.len())
            .finish()
    }
}

impl Default for SuggestionModel {
    fn default() -> Self {
        Self::new()
    }
}

/// `QCoreApplication::translate(…, n)`: the translation with every `%n` replaced by `n`.
fn tr(translate: Translate<'_>, source: &'static str, n: Option<i64>) -> String {
    let text = translate(source, n);
    match n {
        Some(n) => text.replace("%n", &n.to_string()),
        None => text,
    }
}

/// "View: " of an extension's view in the slash menu, in the UI language.
fn view_item_prefix(locale: UiLocale) -> &'static str {
    match locale {
        UiLocale::Polish => "Widok: ",
        UiLocale::German => "Ansicht: ",
        UiLocale::English => "View: ",
    }
}

impl SuggestionModel {
    pub fn new() -> Self {
        SuggestionModel {
            host: None,
            mode: String::new(),
            filter: String::new(),
            token: String::new(),
            locale: UiLocale::Polish,
            fixed_now: String::new(),
            current_path: String::new(),
            limit: 12,
            extension_items: Vec::new(),
            unavailable: Vec::new(),
            items: Vec::new(),
            default_index: 0,
            time_zone: jiff::tz::TimeZone::UTC,
            translate: &english,
            events: Vec::new(),
        }
    }

    // --- Events ---------------------------------------------------------------------------------

    /// The signals since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<SuggestionEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn events(&self) -> &[SuggestionEvent] {
        &self.events
    }

    fn emit(&mut self, e: SuggestionEvent) {
        self.events.push(e);
    }

    /// The host's signal `event`: the index changed — the rows follow it while there is a mode
    /// (closed: nothing to show).
    pub fn handle_host_event(&mut self, event: &HostEvent) {
        if *event == HostEvent::IndexChanged && !self.mode.is_empty() {
            self.refresh();
        }
    }

    // --- Rows -----------------------------------------------------------------------------------

    pub fn count(&self) -> usize {
        self.items.len()
    }

    pub fn items(&self) -> &[SuggestionItem] {
        &self.items
    }

    /// Row `row`; `None` for an invalid row.
    pub fn get(&self, row: isize) -> Option<&SuggestionItem> {
        usize::try_from(row).ok().and_then(|r| self.items.get(r))
    }

    /// The row highlighted when the items change (Enter/Tab take it).
    pub fn default_index(&self) -> usize {
        self.default_index
    }

    // --- Properties -----------------------------------------------------------------------------

    pub fn host(&self) -> Option<&Rc<dyn EditorHost>> {
        self.host.as_ref()
    }

    pub fn set_host(&mut self, host: Option<Rc<dyn EditorHost>>) {
        let same = match (&self.host, &host) {
            (None, None) => true,
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            _ => false,
        };
        if same {
            return;
        }
        self.host = host;
        self.emit(SuggestionEvent::HostChanged);
        self.refresh();
    }

    pub fn mode(&self) -> &str {
        &self.mode
    }

    pub fn set_mode(&mut self, mode: &str) {
        if self.mode == mode {
            return;
        }
        self.mode = mode.to_owned();
        self.emit(SuggestionEvent::ModeChanged);
        self.refresh();
    }

    pub fn filter(&self) -> &str {
        &self.filter
    }

    pub fn set_filter(&mut self, filter: &str) {
        if self.filter == filter {
            return;
        }
        self.filter = filter.to_owned();
        self.emit(SuggestionEvent::FilterChanged);
        self.refresh();
    }

    /// The trigger token of date mode ("⏰", "⏰!", "📅", "⏳", "🛫", "@").
    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn set_token(&mut self, token: &str) {
        if self.token == token {
            return;
        }
        self.token = token.to_owned();
        self.emit(SuggestionEvent::TokenChanged);
        self.refresh();
    }

    /// "pl" (default), "en" or "de": names of slash commands, date descriptions.
    pub fn locale(&self) -> &'static str {
        brulion_dates::language_code(self.locale)
    }

    pub fn set_locale(&mut self, locale: &str) {
        let locale = brulion_dates::ui_locale_or(locale);
        if self.locale == locale {
            return;
        }
        self.locale = locale;
        self.emit(SuggestionEvent::LocaleChanged);
        self.refresh();
    }

    /// Fixed clock "YYYY-MM-DD HH:mm" (tests, screenshots); empty: the host's clock.
    pub fn now(&self) -> &str {
        &self.fixed_now
    }

    pub fn set_now(&mut self, now: &str) {
        if self.fixed_now == now {
            return;
        }
        self.fixed_now = now.to_owned();
        self.emit(SuggestionEvent::NowChanged);
        self.refresh();
    }

    /// The page being edited ("create page" suggestions, links from it).
    pub fn current_path(&self) -> &str {
        &self.current_path
    }

    pub fn set_current_path(&mut self, path: &str) {
        if self.current_path == path {
            return;
        }
        self.current_path = path.to_owned();
        self.emit(SuggestionEvent::CurrentPathChanged);
    }

    /// Most items of a list (pages, blocks, tags, dates, templates); a slash list is never
    /// capped.
    pub fn limit(&self) -> usize {
        self.limit
    }

    pub fn set_limit(&mut self, limit: usize) {
        let limit = limit.max(1);
        if self.limit == limit {
            return;
        }
        self.limit = limit;
        self.emit(SuggestionEvent::LimitChanged);
        self.refresh();
    }

    /// The extensions' items of the slash menu, offered after the views by their labels (or the
    /// extension's title, the subtitle).
    pub fn extension_items(&self) -> &[SlashContribution] {
        &self.extension_items
    }

    pub fn set_extension_items(&mut self, items: Vec<SlashContribution>) {
        if self.extension_items == items {
            return;
        }
        self.extension_items = items;
        self.emit(SuggestionEvent::ExtensionItemsChanged);
        if self.mode == "slash" {
            // (other lists do not show them)
            self.refresh();
        }
    }

    /// Ids of the slash commands this build cannot run (left out of the slash list).
    pub fn set_unavailable_slash_commands(&mut self, ids: Vec<String>) {
        self.unavailable = ids;
    }

    /// The zone natural dates are read in.
    pub fn set_time_zone(&mut self, zone: jiff::tz::TimeZone) {
        self.time_zone = zone;
    }

    /// The translator of the popup's own texts ("New page", "Page in %1", "%n block(s)").
    pub fn set_translate(&mut self, translate: Translate<'static>) {
        self.translate = translate;
    }

    // --- Commands -------------------------------------------------------------------------------

    /// The completion trigger at byte `cursor` of `text` (`None`: none), see
    /// [`blocktext::completion_trigger_at`].
    pub fn detect(&self, text: &str, cursor: usize) -> Option<CompletionTrigger> {
        blocktext::completion_trigger_at(text, cursor)
    }

    /// Set mode, filter and token in one go (one refresh), as a [`detect`](Self::detect)
    /// result gives them.
    pub fn set_trigger(&mut self, mode: &str, filter: &str, token: &str) {
        let mode_change = mode != self.mode;
        let filter_change = filter != self.filter;
        let token_change = token != self.token;
        if !mode_change && !filter_change && !token_change {
            return;
        }
        self.mode = mode.to_owned();
        self.filter = filter.to_owned();
        self.token = token.to_owned();
        if mode_change {
            self.emit(SuggestionEvent::ModeChanged);
        }
        if filter_change {
            self.emit(SuggestionEvent::FilterChanged);
        }
        if token_change {
            self.emit(SuggestionEvent::TokenChanged);
        }
        self.refresh();
    }

    /// [`set_trigger`](Self::set_trigger) from a [`detect`](Self::detect) result (`None`: no
    /// mode, filter or token).
    pub fn set_trigger_from(&mut self, trigger: Option<&CompletionTrigger>) {
        match trigger {
            Some(t) => self.set_trigger(&t.mode.clone(), &t.filter.clone(), &t.token.clone()),
            None => self.set_trigger("", "", ""),
        }
    }

    /// The popup closed: no mode, filter or token, no items — an index change computes nothing
    /// until the next trigger.
    pub fn clear(&mut self) {
        self.set_trigger("", "", "");
    }

    /// Recompute the items.
    pub fn refresh(&mut self) {
        let mut items = match self.mode.as_str() {
            "pages" => self.page_items(),
            "blocks" => self.block_items(),
            "tags" => self.tag_items(),
            "slash" => self.slash_items(),
            "date" => self.date_items(),
            "templates" => self.template_items(),
            "macros" => self.macro_items(),
            _ => Vec::new(),
        };
        // "Create page" ends the list on top of `limit` matches; Enter takes the first row. The
        // slash commands are never capped: a fixed list of light rows, each reachable by
        // scrolling, a bare "/" included.
        let create = items.last().is_some_and(|i| i.kind == "create");
        if self.mode != "slash" && items.len() > self.limit + usize::from(create) {
            let create_item = if create { items.pop() } else { None };
            items.truncate(self.limit);
            items.extend(create_item);
        }
        let default_index = 0;
        if items == self.items && default_index == self.default_index {
            return;
        }
        let old_count = self.items.len();
        let default_change = default_index != self.default_index;
        self.items = items;
        self.default_index = default_index;
        self.emit(SuggestionEvent::Reset);
        if old_count != self.items.len() {
            self.emit(SuggestionEvent::CountChanged);
        }
        if default_change {
            self.emit(SuggestionEvent::DefaultIndexChanged);
        }
    }

    // --- The lists ------------------------------------------------------------------------------

    fn current_date_time(&self) -> DateTime {
        if !self.fixed_now.is_empty()
            && let Some(spec) = brulion_dates::parse_date_spec(&self.fixed_now)
        {
            return spec
                .date
                .to_datetime(spec.time.unwrap_or(jiff::civil::Time::midnight()));
        }
        self.host
            .as_ref()
            .map_or(DateTime::constant(2000, 1, 1, 0, 0, 0, 0), |h| h.now())
    }

    fn page_items(&self) -> Vec<SuggestionItem> {
        let mut out = Vec::new();
        let Some(host) = &self.host else { return out };
        let typed = self.filter.trim();
        // Compared as the search does: case, diacritics and runs of spaces aside.
        let key = |s: &str| brulion_text::fold_key(&brulion_qt::simplified(s));
        let typed_key = key(typed);
        // A link that already reaches a page or file (one ranked below the limit) creates
        // nothing either.
        let mut exact =
            !typed.is_empty() && !host.resolve_link(typed, &self.current_path).is_empty();
        for p in host.suggest_pages(typed, self.limit) {
            let alias = p.alias.clone().unwrap_or_default();
            let folder = if p.folder.is_empty() {
                brulion_util::paths::dirname(&p.path).to_owned()
            } else {
                p.folder.clone()
            };
            if key(&p.title) == typed_key
                || (!alias.is_empty() && key(&alias) == typed_key)
                || (!p.path.is_empty()
                    && key(brulion_util::paths::strip_markdown_extension(&p.path)) == typed_key)
            {
                exact = true;
            }
            // The title alone may name another page of that name (the shortest path wins): then
            // the link names this one by its shortest unique path ("Projekty/Dom").
            let mut target = if p.path.is_empty() {
                p.title.clone()
            } else {
                host.link_target(&p.path, &self.current_path)
            };
            if target.is_empty() {
                target = p.title.clone();
            }
            let mut it = if alias.is_empty() {
                item("page", &p.title, &folder, "file-text", &target)
            } else {
                item(
                    "alias",
                    &alias,
                    &format!("→ {}", p.title),
                    "file-text",
                    &format!("{target}|{alias}"),
                )
            };
            it.path = p.path.clone();
            out.push(it);
        }
        // Last, under the matches (refresh() keeps it on top of `limit` of them): an exact or
        // prefix match ranks above it.
        if !typed.is_empty() && !exact {
            out.push(item(
                "create",
                typed,
                &tr(self.translate, "New page", None),
                "plus",
                typed,
            ));
        }
        out
    }

    fn block_items(&self) -> Vec<SuggestionItem> {
        let mut out = Vec::new();
        let Some(host) = &self.host else { return out };
        for b in host.suggest_blocks(self.filter.trim(), self.limit) {
            let mut t = brulion_qt::simplified(&b.text);
            if brulion_util::strings::utf16_len(&t) > 90 {
                t = format!("{}…", brulion_qt::left(&t, 89));
            }
            let mut it = item(
                "block",
                &t,
                brulion_util::paths::page_title(&b.path),
                "link",
                "",
            );
            it.path = b.path.clone();
            it.line = b.line as isize;
            it.block_id = b.block_id.clone();
            out.push(it);
        }
        out
    }

    fn macro_items(&self) -> Vec<SuggestionItem> {
        // The macros the extensions offer (docs/SYNTAX.md §13 "Macros"): `{{ext:silownia/rekord …}}`.
        let mut out = Vec::new();
        let Some(host) = &self.host else { return out };
        let mut typed = self.filter.trim();
        if brulion_qt::starts_with_ignoring_case(typed, "ext:") {
            // (Four characters: what folds to "ext:" is in the BMP, as the C++'s mid(4) counts.)
            typed = typed.char_indices().nth(4).map_or("", |(i, _)| &typed[i..]);
        }
        for m in host.suggest_macros(typed, self.limit) {
            let icon = if m.icon.is_empty() {
                "puzzle"
            } else {
                m.icon.as_str()
            };
            let mut it = item("macro", &m.title, &m.subtitle, icon, &m.insert_text);
            it.hint = m.hint.clone();
            out.push(it);
        }
        out
    }

    fn tag_items(&self) -> Vec<SuggestionItem> {
        let mut out = Vec::new();
        let Some(host) = &self.host else { return out };
        let typed = brulion_util::unicode::nfc(self.filter.trim()).into_owned();
        // Tags in use and pages (a tag names a page, docs/SYNTAX.md §3); the one already typed
        // out (in any letter case) has nothing to complete.
        for t in host.suggest_tags(self.filter.trim(), self.limit) {
            if t.tag.is_empty()
                || brulion_qt::eq_ignoring_case(&brulion_util::unicode::nfc(&t.tag), &typed)
            {
                continue;
            }
            let (path, title, folder) = t.page.clone().unwrap_or_default();
            let mut subtitle;
            let mut icon = "hash";
            if t.kind == "page" {
                subtitle = if folder.is_empty() {
                    tr(self.translate, "Page", None)
                } else {
                    tr(self.translate, "Page in %1", None).replace("%1", &folder)
                };
                icon = "file-text";
            } else {
                subtitle = if t.count > 0 {
                    tr(self.translate, "%n block(s)", Some(t.count as i64))
                } else {
                    String::new()
                };
                // The page the tag opens, when its name says something else (an alias, a folder).
                if !title.is_empty()
                    && !brulion_qt::eq_ignoring_case(&title, brulion_util::paths::basename(&t.tag))
                {
                    subtitle.push_str(if subtitle.is_empty() {
                        "→ "
                    } else {
                        " · → "
                    });
                    subtitle.push_str(&title);
                }
            }
            let mut it = item("tag", &format!("#{}", t.tag), &subtitle, icon, &t.tag);
            it.path = path;
            out.push(it);
        }
        out
    }

    fn slash_items(&self) -> Vec<SuggestionItem> {
        let mut out = Vec::new();
        let mut ranks: Vec<usize> = Vec::new(); // of the commands in `out`
        for c in blocktext::filter_slash_commands(&self.filter, &self.unavailable) {
            // Subtitle: what the command writes ("⏰ data godzina"), not the name in another
            // language.
            let mut it = item(
                "command",
                c.name(self.locale),
                c.syntax(self.locale),
                c.icon,
                "",
            );
            it.hint = c.hint.to_owned();
            it.command = c.id.to_owned();
            out.push(it);
            ranks.push(blocktext::slash_command_rank(c, &self.filter).unwrap_or(0));
        }
        // The extensions' own items: by their labels, ranked as the commands' names are (at the
        // start, at a word's start, anywhere), or by the extension's title — the subtitle — as a
        // command's keyword; among the commands of the same rank, after them.
        let mut extension_items: Vec<(usize, SuggestionItem)> = Vec::new();
        for c in &self.extension_items {
            let mut rank = blocktext::slash_match_rank(&c.label, &self.filter);
            if rank.is_none() && blocktext::slash_match_rank(&c.title, &self.filter).is_some() {
                rank = Some(3);
            }
            let Some(rank) = rank.filter(|_| !c.label.is_empty()) else {
                continue;
            };
            let icon = if c.icon.is_empty() {
                "puzzle"
            } else {
                c.icon.as_str()
            };
            let mut it = item("command", &c.label, &c.title, icon, &c.insert);
            it.command = format!("ext:{}/{}", c.extension, c.id);
            it.extension = c.extension.clone();
            it.item_id = c.id.clone();
            extension_items.push((rank, it));
        }
        extension_items.sort_by_key(|e| e.0); // stable
        let mut at = 0; // where the next one goes: after the commands ranked as high
        for (rank, it) in extension_items {
            while at < ranks.len() && ranks[at] <= rank {
                at += 1;
            }
            out.insert(at, it);
            ranks.insert(at, rank);
            at += 1;
        }
        // The views of extensions, each a ```view block: offered by their titles, and all of them
        // for "view" / "widok" / "ansicht".
        if let Some(host) = &self.host {
            let typed = brulion_qt::simplified(&brulion_text::fold_key(&self.filter));
            let all = !typed.is_empty()
                && ["view", "widok", "ansicht"]
                    .iter()
                    .any(|w| w.starts_with(typed.as_str()));
            for view in host.embeddable_views() {
                if !typed.is_empty()
                    && !all
                    && !brulion_text::fold_key(&view.title).contains(&typed)
                {
                    continue;
                }
                let mut it = item(
                    "command",
                    &format!("{}{}", view_item_prefix(self.locale), view.title),
                    &format!("```view {}", view.source),
                    &view.icon,
                    "",
                );
                it.command = format!("view:{}", view.source);
                out.push(it);
            }
        }
        out
    }

    fn date_items(&self) -> Vec<SuggestionItem> {
        let mut out = Vec::new();
        let now = self.current_date_time();
        let today = now.date();
        let config = blocktext::markdown_vault_config(&blocktext::vault_config_from_map(
            &self
                .host
                .as_ref()
                .map(|h| h.vault_config())
                .unwrap_or_default(),
        ));
        let locale = self.locale;
        let reminder_token = self.token.starts_with('⏰');
        let at = self.token == "@";
        let clock = brulion_dates::Now::new(now, self.time_zone.clone());

        let add_spec = |mut spec: DateSpec, phrase: &str, out: &mut Vec<SuggestionItem>| {
            if reminder_token && spec.time.is_none() {
                spec.time = Some(config.default_reminder_time);
            }
            let value = spec.to_string();
            let human = brulion_dates::format_human(&spec, locale, Some(today));
            let weekday =
                brulion_dates::format_date_short(spec.date, locale, Some(i32::from(today.year())));
            let subtitle = if human == weekday || human.starts_with(&weekday) {
                human
            } else {
                format!("{human} · {weekday}")
            };
            if at {
                let journal_path =
                    brulion_markdown::journal_path_for_date(spec.date, &config, QtLocale::C);
                let journal = format!("[[{}]]", brulion_util::paths::page_title(&journal_path));
                let mut j = item("journal", &journal, &subtitle, "book-open", &journal);
                j.hint = phrase.to_owned();
                out.push(j);
                out.push(item(
                    "date",
                    &value,
                    &subtitle,
                    "calendar",
                    &format!("📅 {value}"),
                ));
                if spec.time.is_some() {
                    out.push(item(
                        "reminder",
                        &format!("⏰ {value}"),
                        &subtitle,
                        "bell",
                        &format!("⏰ {value}"),
                    ));
                }
                return;
            }
            let mut d = item(
                "date",
                &value,
                &subtitle,
                if reminder_token { "bell" } else { "calendar" },
                &value,
            );
            d.hint = phrase.to_owned();
            out.push(d);
        };

        let phrase = self.filter.trim();
        if !phrase.is_empty()
            && let Some(found) =
                brulion_dates::parse_natural_date(phrase, &clock, config.week_starts_on, locale)
            && found.start == 0
            && found.length == phrase.len()
        {
            add_spec(found.spec, phrase, &mut out);
            return out;
        }
        if at && phrase.is_empty() {
            return out; // "@" alone: wait for a phrase (e-mail addresses, mentions)
        }
        // Suggestions: common phrases matching what was typed so far.
        let phrases: &[&str] = if locale == UiLocale::Polish {
            &[
                "dziś",
                "jutro",
                "pojutrze",
                "w poniedziałek",
                "za tydzień",
                "za 2 godziny",
            ]
        } else {
            &[
                "today",
                "tomorrow",
                "day after tomorrow",
                "next monday",
                "next week",
                "in 2 hours",
            ]
        };
        let key = brulion_text::fold_key(phrase);
        for p in phrases {
            if !key.is_empty() && !brulion_text::fold_key(p).starts_with(&key) {
                continue;
            }
            if !reminder_token && p.contains('2') {
                continue; // hours only make sense for reminders
            }
            if let Some(found) =
                brulion_dates::parse_natural_date(p, &clock, config.week_starts_on, locale)
            {
                add_spec(found.spec, p, &mut out);
            }
        }
        out
    }

    fn template_items(&self) -> Vec<SuggestionItem> {
        let mut out = Vec::new();
        let Some(host) = &self.host else { return out };
        let key = brulion_text::fold_key(self.filter.trim());
        for t in host.templates() {
            if !key.is_empty() && !brulion_text::fold_key(&t.title).contains(&key) {
                continue;
            }
            let mut it = item("template", &t.title, &t.path, "sparkles", "");
            it.path = t.path.clone();
            out.push(it);
        }
        out
    }
}

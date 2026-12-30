//! Open tab state management, retargeting across renames/merges, localization, and destination labels.

use brulion_util::paths;
use serde_json::Value as JsonValue;

use crate::methods::rpc_method;
use crate::protocol::{
    DestinationKind, NavigateTarget, RpcError, TabIdParams, TabItem, TabsOpenParams, TabsPinParams,
    TabsState, UiLanguage,
};

use super::*;

pub(super) fn tab_references_prefix(tab: &TabItem, prefix: &str) -> bool {
    tab.target
        .page_id
        .as_deref()
        .is_some_and(|p| p.starts_with(prefix))
        || tab
            .target
            .canvas_id
            .as_deref()
            .is_some_and(|p| p.starts_with(prefix))
        || tab
            .target
            .base_id
            .as_deref()
            .is_some_and(|p| p.starts_with(prefix))
        || tab
            .target
            .file_path
            .as_deref()
            .is_some_and(|p| p.starts_with(prefix))
}

pub(super) fn default_journal_tab(language: UiLanguage) -> TabItem {
    TabItem {
        id: "tab-journal".to_string(),
        title: destination_label(DestinationKind::Journal, language),
        target: NavigateTarget::destination(DestinationKind::Journal),
        pinned: None,
    }
}

pub(super) fn destination_label(dest: DestinationKind, language: UiLanguage) -> String {
    match (dest, language) {
        (DestinationKind::Journal, UiLanguage::Pl) => "Dziennik",
        (DestinationKind::Journal, UiLanguage::En) => "Journal",
        (DestinationKind::Journal, UiLanguage::De) => "Tagebuch",
        (DestinationKind::Calendar, UiLanguage::Pl) => "Kalendarz",
        (DestinationKind::Calendar, UiLanguage::En) => "Calendar",
        (DestinationKind::Calendar, UiLanguage::De) => "Kalender",
        (DestinationKind::Tasks, UiLanguage::Pl) => "Zadania",
        (DestinationKind::Tasks, UiLanguage::En) => "Tasks",
        (DestinationKind::Tasks, UiLanguage::De) => "Aufgaben",
        (DestinationKind::Flashcards, UiLanguage::Pl) => "Fiszki",
        (DestinationKind::Flashcards, UiLanguage::En) => "Flashcards",
        (DestinationKind::Flashcards, UiLanguage::De) => "Lernkarten",
        (DestinationKind::Habits, UiLanguage::Pl) => "Nawyki",
        (DestinationKind::Habits, UiLanguage::En) => "Habits",
        (DestinationKind::Habits, UiLanguage::De) => "Gewohnheiten",
        (DestinationKind::Gym, UiLanguage::Pl) => "Siłownia",
        (DestinationKind::Gym, UiLanguage::En) => "Gym",
        (DestinationKind::Gym, UiLanguage::De) => "Training",
        (DestinationKind::Canvas, UiLanguage::Pl) => "Tablica",
        (DestinationKind::Canvas, UiLanguage::En) => "Canvas",
        (DestinationKind::Canvas, UiLanguage::De) => "Canvas",
        (DestinationKind::Bases, UiLanguage::Pl) => "Bazy",
        (DestinationKind::Bases, UiLanguage::En) => "Bases",
        (DestinationKind::Bases, UiLanguage::De) => "Bases",
        (DestinationKind::AllPages, UiLanguage::Pl) => "Wszystkie strony",
        (DestinationKind::AllPages, UiLanguage::En) => "All Pages",
        (DestinationKind::AllPages, UiLanguage::De) => "Alle Seiten",
        (DestinationKind::Tags, UiLanguage::Pl) => "Tagi",
        (DestinationKind::Tags, UiLanguage::En) => "Tags",
        (DestinationKind::Tags, UiLanguage::De) => "Tags",
        (DestinationKind::Graph, UiLanguage::Pl) => "Graf",
        (DestinationKind::Graph, UiLanguage::En) => "Graph",
        (DestinationKind::Graph, UiLanguage::De) => "Graph",
        (DestinationKind::Search, UiLanguage::Pl) => "Szukaj",
        (DestinationKind::Search, UiLanguage::En) => "Search",
        (DestinationKind::Search, UiLanguage::De) => "Suche",
        (DestinationKind::Attachments, UiLanguage::Pl) => "Załączniki",
        (DestinationKind::Attachments, UiLanguage::En) => "Attachments",
        (DestinationKind::Attachments, UiLanguage::De) => "Anhänge",
        (DestinationKind::Agents, UiLanguage::Pl) => "Agenci",
        (DestinationKind::Agents, UiLanguage::En) => "Agents",
        (DestinationKind::Agents, UiLanguage::De) => "Agenten",
        (DestinationKind::Projects, UiLanguage::Pl) => "Projekty",
        (DestinationKind::Projects, UiLanguage::En) => "Projects",
        (DestinationKind::Projects, UiLanguage::De) => "Projekte",
        (DestinationKind::Extensions, UiLanguage::Pl) => "Rozszerzenia",
        (DestinationKind::Extensions, UiLanguage::En) => "Extensions",
        (DestinationKind::Extensions, UiLanguage::De) => "Erweiterungen",
        (DestinationKind::Settings, UiLanguage::Pl) => "Ustawienia",
        (DestinationKind::Settings, UiLanguage::En) => "Settings",
        (DestinationKind::Settings, UiLanguage::De) => "Einstellungen",
        (DestinationKind::Page, UiLanguage::Pl) => "Strona",
        (DestinationKind::Page, UiLanguage::En) => "Page",
        (DestinationKind::Page, UiLanguage::De) => "Seite",
        (DestinationKind::Pdf, UiLanguage::Pl) => "PDF",
        (DestinationKind::Pdf, UiLanguage::En) => "PDF",
        (DestinationKind::Pdf, UiLanguage::De) => "PDF",
        (DestinationKind::WebViewer, UiLanguage::Pl) => "Przeglądarka WWW",
        (DestinationKind::WebViewer, UiLanguage::En) => "Web Viewer",
        (DestinationKind::WebViewer, UiLanguage::De) => "Web-Viewer",
        (DestinationKind::Extension, UiLanguage::Pl) => "Rozszerzenie",
        (DestinationKind::Extension, UiLanguage::En) => "Extension",
        (DestinationKind::Extension, UiLanguage::De) => "Erweiterung",
    }
    .to_string()
}

pub(super) fn same_target(a: &NavigateTarget, b: &NavigateTarget) -> bool {
    a.destination == b.destination
        && a.page_id == b.page_id
        && a.thread_id == b.thread_id
        && a.project == b.project
        && a.tag == b.tag
        && a.date == b.date
        && a.canvas_id == b.canvas_id
        && a.base_id == b.base_id
        && a.file_path == b.file_path
        && a.url == b.url
        && a.extension_id == b.extension_id
        && a.view_id == b.view_id
}

impl AppShell {
    pub(super) fn tabs_state(&self) -> TabsState {
        TabsState {
            tabs: self.tabs.clone(),
            active_tab_id: self.active_tab_id.clone(),
        }
    }

    pub(super) fn tabs_open(&mut self, params: TabsOpenParams) -> TabsState {
        if let Some(existing) = self
            .tabs
            .iter()
            .find(|t| same_target(&t.target, &params.target))
        {
            if params.activate != Some(false) {
                self.active_tab_id = existing.id.clone();
            }
            return self.tabs_state();
        }
        let title = params
            .title
            .filter(|t| !t.trim().is_empty())
            .or_else(|| {
                params.target.page_id.as_deref().map(|pid| {
                    self.open
                        .as_ref()
                        .and_then(|o| o.index.note(pid).map(|n| n.title.clone()))
                        .unwrap_or_else(|| paths::page_title(pid).to_string())
                })
            })
            .unwrap_or_else(|| {
                destination_label(params.target.destination, self.settings.language)
            });

        if params.replace == Some(true)
            && let Some(active) = self.tabs.iter_mut().find(|t| t.id == self.active_tab_id)
            && !active.pinned.unwrap_or(false)
        {
            active.title = title;
            active.target = params.target;
            return self.tabs_state();
        }

        let tab_id = self.next_id("tab");
        let tab = TabItem {
            id: tab_id.clone(),
            title,
            target: params.target,
            pinned: None,
        };
        self.tabs.push(tab);
        if params.activate != Some(false) {
            self.active_tab_id = tab_id;
        }
        self.tabs_state()
    }

    pub(super) fn tabs_close(&mut self, tab_id: &str) -> TabsState {
        if let Some(pos) = self.tabs.iter().position(|t| t.id == tab_id) {
            if self.tabs[pos].pinned.unwrap_or(false) {
                return self.tabs_state();
            }
            let was_active = self.active_tab_id == tab_id;
            self.tabs.remove(pos);
            if was_active && !self.tabs.is_empty() {
                let next_idx = pos.saturating_sub(1).min(self.tabs.len() - 1);
                self.active_tab_id = self.tabs[next_idx].id.clone();
            }
            self.ensure_valid_tabs();
        }
        self.tabs_state()
    }

    pub(super) fn tabs_select(&mut self, tab_id: &str) -> TabsState {
        if self.tabs.iter().any(|t| t.id == tab_id) {
            self.active_tab_id = tab_id.to_string();
        }
        self.tabs_state()
    }

    pub(super) fn tabs_pin(&mut self, tab_id: &str, pinned: bool) -> TabsState {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.pinned = pinned.then_some(true);
        }
        // Keep pinned tabs ordered at the start of the strip
        self.tabs
            .sort_by_key(|t| usize::from(!t.pinned.unwrap_or(false)));
        self.tabs_state()
    }

    pub(super) fn retarget_tabs(&mut self, old_path: &str, new_path: &str, new_title: &str) {
        for tab in &mut self.tabs {
            if tab.target.destination == DestinationKind::Page
                && tab.target.page_id.as_deref() == Some(old_path)
            {
                tab.target.page_id = Some(new_path.to_string());
                tab.title = new_title.to_string();
            }
        }
    }

    pub(super) fn retarget_folder_tabs(&mut self, old_folder: &str, new_folder: &str) {
        let prefix = format!("{old_folder}/");
        let rewrite = |slot: &mut Option<String>| {
            if let Some(current) = slot.as_deref()
                && let Some(tail) = current.strip_prefix(&prefix)
            {
                *slot = Some(format!("{new_folder}/{tail}"));
            }
        };
        for tab in &mut self.tabs {
            rewrite(&mut tab.target.page_id);
            rewrite(&mut tab.target.canvas_id);
            rewrite(&mut tab.target.base_id);
            rewrite(&mut tab.target.file_path);
        }
    }

    /// After `page.merge` deleted `source`: its tabs show `target` instead, with `target` open in
    /// one tab only — the target's own tab when it had one, else the first of the source's. The
    /// active tab stays on the merged page; a pinned source tab leaves its keeper pinned.
    pub(super) fn merge_tabs_into(&mut self, source: &str, target: &str, target_title: &str) {
        let shows = |tab: &TabItem, page: &str| {
            tab.target.destination == DestinationKind::Page
                && tab.target.page_id.as_deref() == Some(page)
        };
        let source_tabs: Vec<(String, bool)> = self
            .tabs
            .iter()
            .filter(|tab| shows(tab, source))
            .map(|tab| (tab.id.clone(), tab.pinned == Some(true)))
            .collect();
        if source_tabs.is_empty() {
            return;
        }
        let keeper = self
            .tabs
            .iter()
            .find(|tab| shows(tab, target))
            .map(|tab| tab.id.clone())
            .unwrap_or_else(|| source_tabs[0].0.clone());
        let was_active = source_tabs.iter().any(|(id, _)| *id == self.active_tab_id);
        let pinned = source_tabs.iter().any(|(_, pinned)| *pinned);
        self.tabs
            .retain(|tab| tab.id == keeper || !shows(tab, source));
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == keeper) {
            if shows(tab, source) {
                tab.target.page_id = Some(target.to_string());
                tab.title = target_title.to_string();
            }
            if pinned {
                tab.pinned = Some(true);
            }
        }
        if was_active {
            self.active_tab_id = keeper;
        }
        self.ensure_valid_tabs();
    }

    pub(super) fn relocalize_tabs(&mut self) {
        let language = self.settings.language;
        for tab in &mut self.tabs {
            if tab.target.page_id.is_some() {
                continue;
            }
            let is_default_title = [UiLanguage::Pl, UiLanguage::En, UiLanguage::De]
                .into_iter()
                .any(|lang| tab.title == destination_label(tab.target.destination, lang));
            if is_default_title {
                tab.title = destination_label(tab.target.destination, language);
            }
        }
    }

    pub(super) fn ensure_valid_tabs(&mut self) {
        if self.tabs.is_empty() {
            let tab = default_journal_tab(self.settings.language);
            self.active_tab_id = tab.id.clone();
            self.tabs.push(tab);
        } else if !self.tabs.iter().any(|t| t.id == self.active_tab_id) {
            self.active_tab_id = self.tabs[0].id.clone();
        }
    }

    pub(super) fn dispatch_tabs(
        &mut self,
        method: &str,
        params: JsonValue,
    ) -> Result<JsonValue, RpcError> {
        match method {
            "tabs.state" => reply::<rpc_method::TabsState>(method, self.tabs_state()),
            "tabs.open" => {
                let p: TabsOpenParams = parse_params::<rpc_method::TabsOpen>(method, params)?;
                reply::<rpc_method::TabsOpen>(method, self.tabs_open(p))
            }
            "tabs.close" => {
                let p: TabIdParams = parse_params::<rpc_method::TabsClose>(method, params)?;
                reply::<rpc_method::TabsClose>(method, self.tabs_close(&p.tab_id))
            }
            "tabs.select" => {
                let p: TabIdParams = parse_params::<rpc_method::TabsSelect>(method, params)?;
                reply::<rpc_method::TabsSelect>(method, self.tabs_select(&p.tab_id))
            }
            "tabs.pin" => {
                let p: TabsPinParams = parse_params::<rpc_method::TabsPin>(method, params)?;
                reply::<rpc_method::TabsPin>(method, self.tabs_pin(&p.tab_id, p.pinned))
            }
            _ => Err(RpcError::unknown_method(method)),
        }
    }
}

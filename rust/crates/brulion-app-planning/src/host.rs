//! What the planning models and actions ask of the shell (`PlanningContext`, the `Workspace` as
//! `EditorHost`): the open vault's index, the clock, and what the shell computes for the views.
//! Answers are plain data; the crate never calls a module it cannot depend on. The C++'s signals
//! are the owner's calls (`index_changed()`, `vault_index_changed()`, `events_changed()` …).

use brulion_index::VaultIndex;
use brulion_markdown::{MacroSpan, MacroView, MacroViewState};
use jiff::civil::{Date, DateTime};

/// The shell as the planning area sees it. All methods are `&self`: the host is shared as
/// `Rc<dyn PlanningHost>` between the models of a view.
pub trait PlanningHost {
    /// Calls `f` once with the open vault's index (`None` while no vault is open). The index is
    /// borrowed for the call only: the host may change it between calls (and then tells the
    /// models: `index_changed()`).
    fn with_index(&self, f: &mut dyn FnMut(Option<&VaultIndex>));

    /// The local wall-clock date and time (the clock the C++ reads with `QDateTime::currentDateTime()`).
    fn now(&self) -> DateTime;

    /// The local date (`QDate::currentDate()`).
    fn today(&self) -> Date {
        self.now().date()
    }

    /// The host computes what macros of extensions show (`EditorHost::rendersMacros`); false: a
    /// macro shows as written.
    fn renders_macros(&self) -> bool {
        false
    }

    /// What a macro of an extension (`{{ext:…}}`) shows in a task of `path`, as the host computed
    /// it (`EditorHost::macroView`; "…" until then): rendering never waits. Told when it changes
    /// with `TaskListModel::macros_changed()`.
    fn macro_view(&self, _span: &MacroSpan, _path: &str) -> MacroView {
        MacroView {
            state: MacroViewState::Unknown,
            ..MacroView::default()
        }
    }

    /// "3 tasks" in the interface's language, with its plural form (`%n tasks` in the
    /// `TasksFilterBar` context).
    fn tasks_label(&self, count: usize) -> String {
        format!("{count} tasks")
    }

    /// An app icon of that name is in the build (`editor::availablePageIcon`).
    fn has_app_icon(&self, _name: &str) -> bool {
        true
    }
}

/// Reads the index through the host: `f` gets the open vault's index, or `None`.
///
/// # Panics
///
/// When the host never calls back (a broken `PlanningHost`).
pub fn read_index<R>(host: &dyn PlanningHost, f: impl FnOnce(Option<&VaultIndex>) -> R) -> R {
    let mut f = Some(f);
    let mut out = None;
    host.with_index(&mut |index| {
        if let Some(f) = f.take() {
            out = Some(f(index));
        }
    });
    out.expect("PlanningHost::with_index must call back")
}

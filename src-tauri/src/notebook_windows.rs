//! Which notebook each window belongs to.
//!
//! One notebook is open at a time, for every window. The main window leads: it opens another one
//! itself. A note's window stays with the notebook it was opened from, and the quick capture and
//! the tray's calendar follow whichever is open. A page's id is a path in its notebook, so a call
//! of a window that still shows another notebook would read and write the note of the same name in
//! the open one: [`NotebookWindows::dispatch`] refuses it before the backend sees it, and
//! [`notebook_bound_handler`] does so for the native commands.
//!
//! Before another notebook is opened, or the open one closed or deleted, whoever asks for it, the
//! notes' windows save what is typed in them ([`let_note_windows_save`]). After it a window with
//! nothing unsaved closes with its notebook, and one that could not save a text keeps it
//! (docs/TAURI.md "Each window has its notebook").

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use brulion_app_shell::{is_about_open_notebook, is_same_notebook};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};
use tokio::sync::oneshot;

use crate::backend::{AppBackend, DispatchOutcome, WatcherTransition};
use crate::platform_desktop::{PAGE_WINDOW_PREFIX, QUICK_CAPTURE_WINDOW, TRAY_CALENDAR_WINDOW};
use crate::rpc::RpcError;
use crate::tray::MAIN_WINDOW;

/// Emitted (`{ id }`) before the open notebook is left: a note's window saves what is typed in it
/// and calls `notebook_window_saved` with the `id`, also when it could not save.
pub const NOTEBOOK_LEAVING_EVENT: &str = "brulion://notebook-leaving";

/// How long the notes' windows are waited for. What one could not save by then stays in it.
pub const LEAVING_GRACE: Duration = Duration::from_secs(3);

/// The native commands a window keeps while its notebook is not the open one: they are about the
/// app or the window (`rpc` decides by its method). Every other command is taken for one that
/// reads or writes the open notebook.
pub(crate) const COMMANDS_ABOUT_THE_APP: &[&str] = &[
    "rpc",
    "notebook_window_saved",
    "quit_app",
    "quit_hold",
    "quit_request",
    "window_hold",
    "show_main_window",
    "desktop_get_startup_theme",
    "desktop_mark_first_paint",
    "diag_log_event",
];

/// What a window does when another notebook is opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowTie {
    /// The main window: it is the one that opens it.
    Leads,
    /// The quick capture and the tray's calendar start again with it (`app.bootstrap`).
    Follows,
    /// A note's window is about its own notebook only.
    Stays,
}

fn tie_of(label: &str) -> WindowTie {
    match label {
        MAIN_WINDOW => WindowTie::Leads,
        QUICK_CAPTURE_WINDOW | TRAY_CALENDAR_WINDOW => WindowTie::Follows,
        _ => WindowTie::Stays,
    }
}

/// A notebook that was opened (`root`, `None` for none) and how many were before it.
#[derive(Debug, Clone, Default)]
pub struct OpenedNotebook {
    nr: u64,
    root: Option<String>,
}

/// A call of a window, and the notebook the windows took for the open one when it was made. The
/// backend answers one call at a time: this one may wait while another notebook is opened.
#[derive(Debug, Clone)]
pub struct WindowCall {
    label: String,
    made_in: Option<String>,
}

/// The windows that save before the notebook is left.
#[derive(Debug)]
struct Leaving {
    awaited: Vec<String>,
    saved: oneshot::Sender<()>,
}

#[derive(Debug, Default)]
struct Windows {
    open: OpenedNotebook,
    /// The one the windows were told of last.
    told: OpenedNotebook,
    /// The notebook of each window that is not the main one.
    notebooks: HashMap<String, Option<String>>,
    last_leaving: u64,
    leaving: HashMap<u64, Leaving>,
}

/// Managed state: the open notebook, and the notebook of each window.
#[derive(Debug, Default)]
pub struct NotebookWindows(Mutex<Windows>);

fn is_same(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => is_same_notebook(a, b),
        (None, None) => true,
        _ => false,
    }
}

impl NotebookWindows {
    fn windows(&self) -> MutexGuard<'_, Windows> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The notebook that is open as the app starts, before any window asks.
    pub fn started_with(&self, root: Option<&str>) {
        let mut windows = self.windows();
        windows.open.root = root.map(str::to_owned);
        windows.told = windows.open.clone();
    }

    /// The notebook that is open, as the windows were told.
    pub fn open_notebook(&self) -> Option<String> {
        self.windows().told.root.clone()
    }

    /// The window belongs to the notebook at `root` from now on.
    pub fn bind(&self, label: &str, root: Option<&str>) {
        self.windows()
            .notebooks
            .insert(label.to_owned(), root.map(str::to_owned));
    }

    /// The window is gone.
    pub fn forget(&self, label: &str) {
        let mut windows = self.windows();
        windows.notebooks.remove(label);
        let asked: Vec<u64> = windows.leaving.keys().copied().collect();
        for id in asked {
            windows.has_saved(label, id);
        }
    }

    /// Whether a note's window is not of the notebook that is open.
    pub fn is_away(&self, label: &str) -> bool {
        let windows = self.windows();
        tie_of(label) == WindowTie::Stays
            && !windows
                .notebooks
                .get(label)
                .is_some_and(|own| is_same(own.as_deref(), windows.open.root.as_deref()))
    }

    /// A call the window `label` makes now.
    pub fn call_from(&self, label: &str) -> WindowCall {
        WindowCall {
            label: label.to_owned(),
            made_in: self.windows().told.root.clone(),
        }
    }

    /// Whether the call is about the notebook at `open`, the one that would answer it.
    pub fn check(
        &self,
        call: &WindowCall,
        method: &str,
        open: Option<&str>,
    ) -> Result<(), RpcError> {
        if !is_about_open_notebook(method) {
            return Ok(());
        }
        if !is_same(call.made_in.as_deref(), open) {
            return Err(RpcError::other_vault());
        }
        let is_of_window = match tie_of(&call.label) {
            WindowTie::Leads => true,
            WindowTie::Follows if method == "app.bootstrap" => true,
            WindowTie::Follows | WindowTie::Stays => self
                .windows()
                .notebooks
                .get(&call.label)
                .is_some_and(|own| is_same(own.as_deref(), open)),
        };
        if is_of_window {
            Ok(())
        } else {
            Err(RpcError::other_vault())
        }
    }

    /// Answers the call with the backend, held by the caller, unless it is about a notebook that is
    /// not open ([`NotebookWindows::check`]): then nothing is read or written. With the notebook the
    /// call opened, if it did, for [`NotebookWindows::tell`].
    pub fn dispatch(
        &self,
        backend: &mut AppBackend,
        call: &WindowCall,
        method: &str,
        params: Value,
    ) -> (DispatchOutcome, Option<OpenedNotebook>) {
        let before = backend.active_vault_path().map(str::to_owned);
        if let Err(refused) = self.check(call, method, before.as_deref()) {
            let outcome = DispatchOutcome {
                result: Err(refused),
                events: Vec::new(),
                watcher: WatcherTransition::default(),
            };
            return (outcome, None);
        }
        let outcome = backend.dispatch_with_effects(method, params);
        let open = backend.active_vault_path();
        let is_other = !is_same(before.as_deref(), open);
        let mut windows = self.windows();
        if is_other {
            windows.open = OpenedNotebook {
                nr: windows.open.nr + 1,
                root: open.map(str::to_owned),
            };
        }
        if tie_of(&call.label) == WindowTie::Follows
            && (is_other || (method == "app.bootstrap" && outcome.result.is_ok()))
        {
            windows
                .notebooks
                .insert(call.label.clone(), open.map(str::to_owned));
        }
        (outcome, is_other.then(|| windows.open.clone()))
    }

    /// The windows hear of `opened` now: what they call from here on is about it.
    pub fn tell(&self, opened: OpenedNotebook) {
        let mut windows = self.windows();
        // (Two that were opened one after the other may be told in the other order.)
        if opened.nr > windows.told.nr {
            windows.told = opened;
        }
    }

    /// Asks the windows of the notebook that is open to save. `None` when it has none.
    fn begin_leaving(&self) -> Option<(u64, oneshot::Receiver<()>)> {
        let mut windows = self.windows();
        let open = windows.open.root.clone();
        let awaited: Vec<String> = windows
            .notebooks
            .iter()
            .filter(|(label, own)| {
                label.starts_with(PAGE_WINDOW_PREFIX) && is_same(own.as_deref(), open.as_deref())
            })
            .map(|(label, _)| label.clone())
            .collect();
        if awaited.is_empty() {
            return None;
        }
        windows.last_leaving += 1;
        let id = windows.last_leaving;
        let (saved, all_saved) = oneshot::channel();
        windows.leaving.insert(id, Leaving { awaited, saved });
        Some((id, all_saved))
    }

    fn end_leaving(&self, id: u64) {
        self.windows().leaving.remove(&id);
    }
}

impl Windows {
    fn has_saved(&mut self, label: &str, id: u64) {
        let Some(leaving) = self.leaving.get_mut(&id) else {
            return;
        };
        leaving.awaited.retain(|awaited| awaited != label);
        if leaving.awaited.is_empty()
            && let Some(Leaving { saved, .. }) = self.leaving.remove(&id)
        {
            // (Nobody waits any more when the time was over.)
            let _ = saved.send(());
        }
    }
}

/// Whether `method` may leave the notebook that is open.
pub fn may_leave_notebook(method: &str) -> bool {
    matches!(
        method,
        "vault.open" | "vault.create" | "vault.close" | "vault.delete" | "vault.openDocs"
    )
}

/// Before the open notebook is left: its notes' windows save what is typed in them. Waits until
/// each has answered, at most [`LEAVING_GRACE`].
pub async fn let_note_windows_save<R: Runtime>(app: &AppHandle<R>) {
    let windows = app.state::<NotebookWindows>();
    let Some((id, all_saved)) = windows.begin_leaving() else {
        return;
    };
    if let Err(e) = app.emit(NOTEBOOK_LEAVING_EVENT, json!({ "id": id })) {
        log::warn!("cannot emit {NOTEBOOK_LEAVING_EVENT}: {e}");
    } else if tokio::time::timeout(LEAVING_GRACE, all_saved)
        .await
        .is_err()
    {
        log::warn!("a note's window has not saved before its notebook is left");
    }
    windows.end_leaving(id);
}

/// `notebook_window_saved { id }` — the window has saved what is typed in it, as far as it could
/// (its answer to `brulion://notebook-leaving`).
#[tauri::command]
pub async fn notebook_window_saved<R: Runtime>(
    window: tauri::WebviewWindow<R>,
    state: State<'_, NotebookWindows>,
    id: u64,
) -> Result<(), String> {
    state.windows().has_saved(window.label(), id);
    Ok(())
}

/// Refuses the native commands of a note's window whose notebook is not the open one, all but
/// [`COMMANDS_ABOUT_THE_APP`], as [`NotebookWindows::check`] refuses its RPC calls.
pub fn notebook_bound_handler<R, F>(
    handler: F,
) -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static
where
    R: Runtime,
    F: Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static,
{
    move |invoke| {
        let is_refused = {
            let window = invoke.message.webview_ref();
            !COMMANDS_ABOUT_THE_APP.contains(&invoke.message.command())
                && window.state::<NotebookWindows>().is_away(window.label())
        };
        if is_refused {
            invoke.resolver.reject(RpcError::other_vault());
            return true;
        }
        handler(invoke)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use tauri::ipc::InvokeBody;
    use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context};
    use tauri::webview::InvokeRequest;
    use tauri::{Listener, WebviewWindow, WebviewWindowBuilder};

    use super::*;
    use crate::startup::StartupGate;

    const NOTE: &str = "Wspólna.md";
    const NOTE_WINDOW: &str = "page-0123456789ab";
    const IN_FIRST: &str = "- żółw\n";
    const IN_SECOND: &str = "- gęś\r\n";

    /// Two notebooks, each with a note of the same name.
    struct Notebooks {
        dir: tempfile::TempDir,
    }

    impl Notebooks {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            for (name, text) in [("Pierwszy", IN_FIRST), ("Drugi", IN_SECOND)] {
                fs::create_dir(dir.path().join(name)).unwrap();
                fs::write(dir.path().join(name).join(NOTE), text).unwrap();
            }
            Notebooks { dir }
        }

        fn root(&self, name: &str) -> String {
            crate::paths::normalize_root_str(&self.dir.path().join(name).to_string_lossy())
        }

        fn note(&self, name: &str) -> String {
            fs::read_to_string(self.dir.path().join(name).join(NOTE)).unwrap()
        }

        /// The app's backend with the first notebook open, and its windows.
        fn open(&self) -> (AppBackend, NotebookWindows) {
            let state: PathBuf = self.dir.path().join("config").join("shell-state.json");
            let mut backend = AppBackend::with_state_path_and_default_vault(Some(state), None);
            backend
                .dispatch("vault.open", json!({ "path": self.root("Pierwszy") }))
                .unwrap();
            let windows = NotebookWindows::default();
            windows.started_with(backend.active_vault_path());
            (backend, windows)
        }
    }

    /// Answers a call the window makes now, and tells the windows what it opened.
    fn call(
        windows: &NotebookWindows,
        backend: &mut AppBackend,
        label: &str,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        let call = windows.call_from(label);
        let (outcome, opened) = windows.dispatch(backend, &call, method, params);
        if let Some(opened) = opened {
            windows.tell(opened);
        }
        outcome.result.map_err(|e| e.code)
    }

    #[test]
    fn a_window_of_another_notebook_reads_and_writes_nothing() {
        let notebooks = Notebooks::new();
        let (mut backend, windows) = notebooks.open();
        let first = notebooks.root("Pierwszy");
        windows.bind(NOTE_WINDOW, Some(&first));
        let write = json!({ "pageId": NOTE, "content": "- żółw i mrówka\n" });
        call(
            &windows,
            &mut backend,
            NOTE_WINDOW,
            "page.write",
            write.clone(),
        )
        .unwrap();
        assert_eq!(notebooks.note("Pierwszy"), "- żółw i mrówka\n");
        assert!(!windows.is_away(NOTE_WINDOW));

        let second = json!({ "path": notebooks.root("Drugi") });
        call(&windows, &mut backend, MAIN_WINDOW, "vault.open", second).unwrap();

        assert!(windows.is_away(NOTE_WINDOW));
        for (method, params) in [
            ("page.write", write.clone()),
            (
                "editor.command",
                json!({ "pageId": NOTE, "command": { "type": "appendBlock", "text": "z okna" } }),
            ),
            ("page.read", json!({ "pageId": NOTE })),
            ("app.bootstrap", json!({})),
            ("vault.close", json!({})),
        ] {
            let answer = call(&windows, &mut backend, NOTE_WINDOW, method, params);
            assert_eq!(answer, Err("other_vault".to_owned()), "{method}");
        }
        assert_eq!(notebooks.note("Drugi"), IN_SECOND);
        // The app's lock is about every window.
        call(
            &windows,
            &mut backend,
            NOTE_WINDOW,
            "lock.status",
            json!({}),
        )
        .unwrap();

        // Its own notebook is open again: the window goes on.
        let again = json!({ "path": first });
        call(&windows, &mut backend, MAIN_WINDOW, "vault.open", again).unwrap();
        let next = json!({ "pageId": NOTE, "content": "- żółw i wydra\n" });
        call(&windows, &mut backend, NOTE_WINDOW, "page.write", next).unwrap();
        assert_eq!(notebooks.note("Pierwszy"), "- żółw i wydra\n");
        assert_eq!(notebooks.note("Drugi"), IN_SECOND);
    }

    #[test]
    fn a_window_whose_notebook_is_unknown_is_refused() {
        let notebooks = Notebooks::new();
        let (mut backend, windows) = notebooks.open();
        let read = json!({ "pageId": NOTE });
        let answer = call(&windows, &mut backend, NOTE_WINDOW, "page.read", read);
        assert_eq!(answer, Err("other_vault".to_owned()));
        assert!(windows.is_away(NOTE_WINDOW));
    }

    #[test]
    fn a_call_that_waited_for_the_switch_is_not_answered_by_the_other_notebook() {
        let notebooks = Notebooks::new();
        let (mut backend, windows) = notebooks.open();
        // Left the block while the other notebook was being opened.
        let waiting = windows.call_from(MAIN_WINDOW);
        let switch = windows.call_from(MAIN_WINDOW);
        let second = json!({ "path": notebooks.root("Drugi") });
        let (outcome, opened) = windows.dispatch(&mut backend, &switch, "vault.open", second);
        outcome.result.unwrap();

        let text =
            json!({ "pageId": NOTE, "command": { "type": "appendBlock", "text": "mrówka" } });
        for late in [&waiting, &windows.call_from(MAIN_WINDOW)] {
            let (outcome, _) = windows.dispatch(&mut backend, late, "editor.command", text.clone());
            assert_eq!(outcome.result.unwrap_err().code, "other_vault");
        }
        assert_eq!(notebooks.note("Drugi"), IN_SECOND);

        windows.tell(opened.expect("another notebook was opened"));
        call(&windows, &mut backend, MAIN_WINDOW, "editor.command", text).unwrap();
        assert_eq!(notebooks.note("Drugi"), "- gęś\r\n- mrówka\r\n");
        assert_eq!(notebooks.note("Pierwszy"), IN_FIRST);
    }

    #[test]
    fn the_windows_hear_of_the_notebook_opened_last() {
        let windows = NotebookWindows::default();
        let opened = |nr, root: &str| OpenedNotebook {
            nr,
            root: Some(root.to_owned()),
        };
        windows.tell(opened(2, "/dom/Trzeci"));
        windows.tell(opened(1, "/dom/Drugi"));
        assert_eq!(windows.open_notebook().as_deref(), Some("/dom/Trzeci"));
    }

    #[test]
    fn the_quick_capture_follows_when_it_starts_again() {
        let notebooks = Notebooks::new();
        let (mut backend, windows) = notebooks.open();
        let capture = json!({ "text": "kupić śliwki" });
        let label = QUICK_CAPTURE_WINDOW;
        // Nothing before its start.
        let early = call(
            &windows,
            &mut backend,
            label,
            "journal.capture",
            capture.clone(),
        );
        assert_eq!(early, Err("other_vault".to_owned()));
        call(&windows, &mut backend, label, "app.bootstrap", json!({})).unwrap();
        call(
            &windows,
            &mut backend,
            label,
            "journal.capture",
            capture.clone(),
        )
        .unwrap();

        let second = json!({ "path": notebooks.root("Drugi") });
        call(&windows, &mut backend, MAIN_WINDOW, "vault.open", second).unwrap();
        let answer = call(
            &windows,
            &mut backend,
            label,
            "journal.capture",
            capture.clone(),
        );
        assert_eq!(answer, Err("other_vault".to_owned()));
        assert!(!notebooks.dir.path().join("Drugi/journals").exists());

        call(&windows, &mut backend, label, "app.bootstrap", json!({})).unwrap();
        call(&windows, &mut backend, label, "journal.capture", capture).unwrap();
        assert!(notebooks.dir.path().join("Drugi/journals").exists());
    }

    #[test]
    fn a_notebook_is_left_once_its_windows_have_answered_or_are_gone() {
        let windows = NotebookWindows::default();
        windows.started_with(Some("/dom/Pierwszy"));
        windows.bind(QUICK_CAPTURE_WINDOW, Some("/dom/Pierwszy"));
        windows.bind("page-c", Some("/dom/Drugi"));
        assert!(
            windows.begin_leaving().is_none(),
            "no note of the open notebook has a window"
        );

        windows.bind("page-a", Some("/dom/Pierwszy"));
        windows.bind("page-b", Some("/dom/Pierwszy/"));
        let (id, mut saved) = windows.begin_leaving().unwrap();
        windows.windows().has_saved("page-a", id);
        windows.windows().has_saved("page-c", id);
        windows.windows().has_saved("page-b", id + 1);
        assert!(saved.try_recv().is_err());
        windows.forget("page-b");
        assert_eq!(saved.try_recv(), Ok(()));

        // An answer after the time was over is about nothing.
        let (id, _) = windows.begin_leaving().unwrap();
        windows.end_leaving(id);
        windows.windows().has_saved("page-a", id);
    }

    /// The app as its windows see it: the real commands behind the real guards.
    struct App {
        app: tauri::App<MockRuntime>,
        main: WebviewWindow<MockRuntime>,
        note: WebviewWindow<MockRuntime>,
    }

    fn invoke(
        window: &WebviewWindow<MockRuntime>,
        command: &str,
        args: Value,
    ) -> Result<Value, Value> {
        let request = InvokeRequest {
            cmd: command.to_owned(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: if cfg!(any(windows, target_os = "android")) {
                "http://tauri.localhost"
            } else {
                "tauri://localhost"
            }
            .parse()
            .unwrap(),
            body: InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_owned(),
        };
        get_ipc_response(window, request).map(|body| body.deserialize().unwrap())
    }

    fn rpc(
        window: &WebviewWindow<MockRuntime>,
        method: &str,
        params: Value,
    ) -> Result<Value, Value> {
        invoke(window, "rpc", json!({ "method": method, "params": params }))
    }

    impl App {
        fn with(notebooks: &Notebooks) -> Self {
            let (backend, windows) = notebooks.open();
            windows.bind(NOTE_WINDOW, backend.active_vault_path());
            let gate = StartupGate::new();
            gate.mark_ready();
            let app = mock_builder()
                .manage(gate)
                .manage(crate::watch::Watchers::default())
                .manage(crate::automation::AutomationRuntime::default())
                .manage(Mutex::new(backend))
                .manage(crate::tray::CloseToTray::default())
                .manage(windows)
                .invoke_handler(notebook_bound_handler(tauri::generate_handler![
                    crate::commands::rpc,
                    crate::commands::backup_reveal_file,
                    crate::tray::quit_hold,
                    crate::tray::window_hold,
                    notebook_window_saved,
                ]))
                .build(mock_context(tauri::test::noop_assets()))
                .unwrap();
            let window = |label: &str| {
                WebviewWindowBuilder::new(&app, label, Default::default())
                    .build()
                    .unwrap()
            };
            let (main, note) = (window(MAIN_WINDOW), window(NOTE_WINDOW));
            App { app, main, note }
        }
    }

    #[test]
    fn a_notes_window_saves_before_another_notebook_opens() {
        let notebooks = Notebooks::new();
        let App { app, main, note } = App::with(&notebooks);
        let window = note.clone();
        app.listen_any(NOTEBOOK_LEAVING_EVENT, move |event| {
            let asked: Value = serde_json::from_str(event.payload()).unwrap();
            let window = window.clone();
            std::thread::spawn(move || {
                // The other notebook waits for it.
                std::thread::sleep(Duration::from_millis(300));
                let typed = json!({ "pageId": NOTE, "content": "- żółw i mrówka\n" });
                rpc(&window, "page.write", typed).unwrap();
                invoke(&window, "notebook_window_saved", asked).unwrap();
            });
        });

        let second = json!({ "path": notebooks.root("Drugi") });
        rpc(&main, "vault.open", second).unwrap();

        assert_eq!(notebooks.note("Pierwszy"), "- żółw i mrówka\n");
        let typed = json!({ "pageId": NOTE, "content": "- z okna\n" });
        let refused = rpc(&note, "page.write", typed).unwrap_err();
        assert_eq!(refused["code"], "other_vault");
        assert_eq!(notebooks.note("Drugi"), IN_SECOND);
        rpc(&main, "page.read", json!({ "pageId": NOTE })).unwrap();
    }

    #[test]
    fn a_window_that_does_not_answer_holds_the_other_notebook_up_no_longer_than_that() {
        let notebooks = Notebooks::new();
        let App {
            app: _app, main, ..
        } = App::with(&notebooks);
        let asked = std::time::Instant::now();
        let second = json!({ "path": notebooks.root("Drugi") });
        rpc(&main, "vault.open", second).unwrap();
        assert!(asked.elapsed() >= LEAVING_GRACE);
        let read = rpc(&main, "page.read", json!({ "pageId": NOTE })).unwrap();
        assert_eq!(read["content"], IN_SECOND);
    }

    #[test]
    fn what_must_not_wait_takes_a_backend_at_work_for_locked() {
        use crate::ipc_server::backend_may_be_locked;
        let notebooks = Notebooks::new();
        let App { app, .. } = App::with(&notebooks);
        let handle = app.handle();
        assert!(!backend_may_be_locked(handle));
        let backend = app.state::<Mutex<AppBackend>>();
        let at_work = backend.lock().unwrap();
        assert!(backend_may_be_locked(handle));
        drop(at_work);
        assert!(!backend_may_be_locked(handle));
    }

    #[test]
    fn a_quit_waits_no_more_for_a_notes_window_that_is_gone() {
        let notebooks = Notebooks::new();
        let App { app, note, .. } = App::with(&notebooks);
        let quit = app.state::<crate::tray::CloseToTray>();
        let awaited = [MAIN_WINDOW, NOTE_WINDOW].map(str::to_owned).to_vec();
        quit.begin_quit(awaited, true).expect("the first request");
        // (As the system tells it; the mock runtime does not.)
        crate::tray::on_window_event(&note.as_ref().window(), &tauri::WindowEvent::Destroyed);
        assert!(quit.window_may_quit(MAIN_WINDOW), "no other window is left");
    }

    #[test]
    fn a_native_command_of_a_window_of_another_notebook_is_refused() {
        let notebooks = Notebooks::new();
        let App { app, note, .. } = App::with(&notebooks);
        let windows = app.state::<NotebookWindows>();
        windows.bind(NOTE_WINDOW, Some(&notebooks.root("Drugi")));
        let refused = invoke(&note, "backup_reveal_file", json!({})).unwrap_err();
        assert_eq!(refused["code"], "other_vault");
        invoke(&note, "notebook_window_saved", json!({ "id": 1 })).unwrap();
        // (It may keep a text that is not saved, which it asks about before it goes.)
        for command in ["window_hold", "quit_hold"] {
            invoke(&note, command, json!({})).unwrap();
        }

        // (In its own notebook the command itself answers: there is no backup of that name.)
        windows.bind(NOTE_WINDOW, Some(&notebooks.root("Pierwszy")));
        let name = json!({ "backupName": "../obcy.zip" });
        let answer = invoke(&note, "backup_reveal_file", name).unwrap_err();
        assert_eq!(answer, "Invalid backup filename");
    }
}

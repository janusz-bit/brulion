# App-control feature map (actions and independent proofs)

Every command below is typed after `scripts/app-control.sh cli` (or `scripts/app-control.sh cli --name <name>`).
Every row pairs an action with the **independent second observation** that proves the app actually
performed it. Surfaces are catalogued separately in `tests/android/mobile-surface-manifest.json`;
view names for `app navigate` live in `src-tauri/src/ipc_server/params.rs` (`map_view_to_destination`).

| # | Feature | Do | Then observe | Also run by |
|---|---|---|---|---|
| 1 | App is up | `app state` | `ready: true`, `vault.path` matches the folder `up` printed, `openPopups: []`, `window.width` matches requested size | `tests/desktop/cli.test.mjs`, `tests/desktop/app-control.test.mjs` |
| 2 | Show a view | `app navigate tasks` | `app wait --route tasks` exits 0; `app state` reports `currentRoute.view == "tasks"` | `tests/desktop/early-ipc-navigate.test.mjs`, `tests/desktop/finding.test.mjs` |
| 3 | Open a page | `app open "Zakupy"` | `app wait --text "zwykły wiersz" --exact`; `app state` reports `currentRoute` (`view: "page"`, `path: "Zakupy.md"`), `pageId`, `pageTitle` | `tests/desktop/app-control.test.mjs` |
| 4 | File written from outside | Write `Od agenta.md` into the notebook folder, then retry `app open "Od agenta"` (0.5 s apart, up to ~20 s) until exit 0 | `app wait --text "Zażółć gęślą jaźń" --exact` exits 0 (watcher indexing is asynchronous; an immediate `app open` can return exit 3 `not_found`) | `tests/desktop/app-control.test.mjs`, `tests/desktop/disk-changes.test.mjs` |
| 5 | Write a block in the journal | `app click --object-name outliner-append-trigger`, `app type "Zażółć gęślą jaźń — dowód"`, `app key "Return, Escape"`, `app wait --idle` | `journals/YYYY-MM-DD.md` in the notebook contains `- Zażółć gęślą jaźń — dowód`; `app find "Zażółć gęślą jaźń — dowód" --exact` returns `total: 1` | `tests/desktop/cli.test.mjs`, `tests/desktop/typing-is-saved.test.mjs` |
| 6 | Quick capture | `app capture "Złap tę myśl: żółw"` | Today's `journals/YYYY-MM-DD.md` file contains `- Złap tę myśl: żółw` | `tests/desktop/journal-days.test.mjs` |
| 7 | Tick a task | `app find --type checkbox` (confirm `checked: false`), then `app click --type checkbox --text "Kupić mąkę żytnią"`, `app wait --idle` | Task line on disk reads `- [x] Kupić mąkę żytnią ✅ YYYY-MM-DD` | `tests/desktop/tasks.test.mjs` |
| 8 | Change a setting | `app set theme light` (`theme` aliases `themeMode`) | `app settings` shows `themeMode` with `value: "light"`; `app changes` records it; screenshot shows the light surface | `tests/desktop/remote-control.test.mjs` |
| 9 | Change the language | `app set language de` | `app state` reports `language: "de"`; `app find "Tagebuch" --exact` returns matching buttons | `tests/desktop/desktop-qa-sweep.test.mjs` |
| 10 | Run a palette command | `app commands` (list ids), then `app command go-tasks` or `app command toggle-outline-style` | `app state` reports `currentRoute.view == "tasks"` or `app settings` reports `outlineStyle: "lines"` | `tests/desktop/remote-control.test.mjs` |
| 11 | Open / close a dialog, menu or sheet | `app key "Ctrl+K"`, then `app key Escape` | `app state` reports `openPopups` containing `dialog` / `listbox` ("Paleta poleceń"), then `openPopups: []` | `tests/desktop/finding.test.mjs`, `tests/desktop/desktop-qa-sweep.test.mjs` |
| 12 | Search | `app navigate search`, `app click --type searchbox`, `app type "szara gęś"` (or `app key "Ctrl+O"`, `app type "zolw"`, `app key Return`) | `app find` locates the result button; clicking it opens the note (`currentRoute.path`) and `app wait --text` finds the matched block | `tests/desktop/finding.test.mjs` |
| 13 | Undo / redo | Edit a block, leave it, click it again, then `app key "Ctrl+Z"` and `app key "Ctrl+Shift+Z"`, `app wait --idle` | `app state` `focusedItem.text` and the note file on disk revert to the original line and then restore the edit | `tests/desktop/undo.test.mjs` |
| 14 | Nothing is broken on screen | `app state`, `app console`, `app events` | `layoutHealth.overflow` is `false`, `layoutHealth.renderError` is `null`, `layoutHealth.clippedPopups` is `[]`, `lastToasts` has no unexpected error, `app console` shows no errors | `tests/desktop/render-errors.test.mjs`, `tests/desktop/desktop-qa-sweep.test.mjs` |
| 15 | Phone width | `scripts/app-control.sh up --name phone --size 412x915`, `app state`, `scripts/app-control.sh shot --name phone /tmp/phone.png` | `app state` reports `window.width == 412` and `window.height == 915`; the PNG is 412×915 px | `tests/desktop/app-control.test.mjs` |
| 16 | Agent thread | `app chat partners`, `app chat list`, `app chat read <id>`, `app chat wait <id>` | `app chat list` lists thread ids and states; `app chat read` returns the recorded turns | `tests/desktop/agents-thread-composer-acp.test.mjs`, `tests/desktop/remote-threads.test.mjs` |
| 17 | Undo live agent changes | `app changes`, `app revert` | `app settings` / `app state` returns to the prior value and `app changes` no longer lists the reverted change | `tests/desktop/remote-control.test.mjs` |
| 18 | Every shared component in each state | `app command component-gallery-open`, then `app set theme light` / `dark` and `shot` | `app wait --object-name component-gallery` exits 0; `app state` reports `openPopups` containing the gallery's `dialog` and `layoutHealth.clippedPopups: []` | `tests/desktop/desktop-qa-sweep.test.mjs` |

## Not provable through the remote control

Input is injected as DOM events (`docs/CLI.md` "Remote control"), so these cannot be proved via
`brulion-cli app …`:

- `:hover` CSS states
- OS clipboard keyboard shortcuts (`Ctrl+C` / `Ctrl+V`)
- Native system file/folder dialogs
- System tray icon and tray menu
- Separate OS windows
- Native OS desktop notifications

## Exit codes worth knowing

- `3` (`timeout` or `not_found`) — `app wait` timed out, `app click` found no matching item, or
  `app open` could not find the page yet
- `5` (`app_not_running` or `remote_control_off`) — no running instance or remote control disabled
  (remember to call `scripts/app-control.sh cli …`, not bare `brulion-cli`)
- `7` (`read_only`) — a mutating command was invoked with `--read-only`
- `0` with `total: 0` — `app find` when nothing matches (check `result.total`, not the exit code)

---
name: app-control
description: Start the real Brulion desktop app aside (its own profile and notebook, on a display nobody sees), drive it and take its pictures. Use it to check a change in the running app before saying it works, to take the before/after screenshots a UI change needs (desktop and phone width), to reproduce a bug a user reported, or whenever asked to run, open, click through or screenshot Brulion.
---

# Driving the real Brulion app

`scripts/app-control.sh` starts the built desktop app with a profile and a notebook of its own, on
Linux on a display nobody sees, with the remote control on. It never opens on the user's screen,
never meets a Brulion they are running, never touches their notes. You drive it with
`brulion-cli app …` (docs/CLI.md "Remote control") through the script.

Never start `src-tauri/target/debug/brulion` yourself on this machine: it would open on the user's
desktop with their real profile.

## Build first (inside `nix develop`)

```bash
npm --prefix web run build                                                   # the frontend the app embeds
(cd src-tauri && cargo build --locked --bin brulion --features tauri/custom-protocol)
(cd rust && cargo build --locked -p brulion-cli)                             # once per checkout
```

After a change in `web/` rebuild both the frontend and the app (the app embeds `web/dist`).

## Start, look, act, stop

```bash
scripts/app-control.sh up                       # desktop window 1200x800, setup done in Polish
scripts/app-control.sh up --name phone --size 412x915    # a second instance, phone width
scripts/app-control.sh cli app state            # route, focused item, open popups, toasts, window
scripts/app-control.sh cli app find Zadania     # items with handles (h12), names, types, geometry
scripts/app-control.sh cli app click --object-name outliner-append-trigger
scripts/app-control.sh cli app type "Zażółć gęślą jaźń"
scripts/app-control.sh cli app key Return
scripts/app-control.sh cli app wait --idle      # nothing moving, nothing loading
scripts/app-control.sh shot /abs/or/relative/journal.png
scripts/app-control.sh down                     # stop and remove the instance (also: --name phone)
```

- **Find things** by `--object-name` (the element's `data-testid`), by text (`app find "Dodaj
  blok"`, `--exact` for all of it) or by `--type` (an ARIA role or a tag: `button`, `dialog`,
  `textbox`, `heading`, `tab`, `option`). `app inspect --depth 4` lists the page as a tree.
- **Wait instead of sleeping**: `app wait --text …`, `--object-name … [--gone]`, `--route tasks`,
  `--idle`. A handle (`h12`) is stale once its element is redrawn: find it again.
- **An item that says `"obscured": true`** has something drawn over it (a dialog): a click lands
  on that. `app state` names the open popups.
- **Notes for the picture**: `up` prints the notebook's folder. Write Markdown files into it (the
  app's watcher shows them within a second or two), or use
  `scripts/app-control.sh cli --vault <folder> page create …`. Then
  `cli app open "Page name"` or `cli app navigate tasks`.
- **Look and language**: `cli app set theme light` (or `dark`), `cli app set density compact`;
  `up --lang en` picks the language in the setup; `up --no-setup` leaves the setup on screen.
- Input is played as DOM events: `:hover` styles, the clipboard's keys and the system's file
  dialogs are out of reach (docs/CLI.md lists what is done instead).

## Proving a change in the running app

- **The second-observation rule.** A command's reply says the request was accepted, not that the
  app did it. Prove every state change with an independent observation made *after* the action: a
  window-reported field of `app state` (`currentRoute`, `openPopups`, `lastToasts`, `focusedItem`,
  `layoutHealth`), an element found on screen (`app find`, `app wait --text`), the note file on
  disk, an entry in `app settings`, or a screenshot.
- **Traps to avoid:** `app navigate` answers from the shell before the window has drawn anything;
  `destination`, `pageId`, `theme`, and `language` in `app state` are the shell's values (prove the
  look with a picture or `app find`, not `theme.dark`). Wait with `app wait`, never a shell sleep.
  `app find` of something absent returns exit `0` with `total: 0`, not an error.
- **Verdicts.** Record one verdict per claim in the pull request description, always with what was
  observed ("works" is not a verdict):
  - **PASS** — observed as claimed (name the command and the independent observation).
  - **FAIL** — observed otherwise (state what was actually seen).
  - **MANUAL** — cannot be observed from here (physical device, real account, human judgment;
    propose for `docs/MANUAL_CHECKS.md`).
  - **NOT RUN** — could be observed and was not (state the exact reason).
- **Which evidence counts** (every screenshot caption names the label and build — commit, CI run,
  or release; the desktop app at 412×915 is not Android):

  | The change | Evidence that counts | Label |
  |---|---|---|
  | logic of a Rust crate, a pure TypeScript function | its unit test (`cargo test` in CI, Vitest on the named file) | — |
  | a React component's logic over the mock transport | Vitest; it says nothing about the running app | `mock transport (Vitest)` |
  | layout and behaviour that need no host | the WASM build in Chromium (`scripts/web-test.sh`, `tests/web/`) | `WASM build in Chromium` |
  | files on disk, the watcher, windows, the remote control, settings, the tray | the real desktop app (`scripts/desktop-test.sh`, this skill) | `real desktop app` |
  | the look, desktop and phone width | pictures from the real desktop app, before and after | `real desktop app`, `desktop app at phone width (412x915)` |
  | insets, the keyboard, the back gesture, native reminders, sharing | Android (`e2e-android`, `tests/android/`), else MANUAL | `Android emulator`, `Android device` |

- Action-and-proof recipes: `.agents/skills/app-control/references/feature-map.md`. Running a CI
  desktop build on a host that cannot compile: `.agents/skills/app-control/references/real-app-without-compiling.md`.

## Before/after screenshots for a pull request

A UI change needs pictures of the desktop and the phone width, before and after (CLAUDE.md).

1. **Before, first.** With the base built, take the pictures you will change:
   `up`, go to the view, `shot before-desktop.png`; `up --name phone --size 412x915`, the same,
   `shot --name phone before-phone.png`; `down` both.
   If your change is made already: commit it (never `git stash`), `git switch --detach origin/main`,
   rebuild, take the pictures, `git switch -`, rebuild.
2. **After**: the same steps with your build. Keep the steps in a small script so both runs are
   the same; end each with `cli app wait --idle` before `shot`.
3. **Look at the pictures** (Read them) before you show them: a setup dialog, a toast or an empty
   notebook in the frame says nothing about the change.
4. **Put them in the PR**: the repository is public, so push them to a side branch and link the raw
   files —

   ```bash
   tree=$(for f in before-desktop.png after-desktop.png before-phone.png after-phone.png; do
     printf '100644 blob %s\t%s\n' "$(git hash-object -w "$f")" "$f"; done | git mktree)
   git push origin "$(git commit-tree "$tree" -m 'PR screenshots'):refs/heads/pr-shots/<topic>"
   # ![before](https://raw.githubusercontent.com/janusz-bit/brulion/pr-shots/<topic>/before-desktop.png)
   ```

## When something is off

- `up` says the app did not come up, and why (it ended, it has no control socket, its window
  does not answer): its output is printed; the whole log is `app.log` in the instance's folder
  (`scripts/app-control.sh env` shows where: `XDG_RUNTIME_DIR` is `…/run`).
- `app_not_running` from `brulion-cli`: you called it without the script; use
  `scripts/app-control.sh cli …`, which gives it the instance's environment.
- A behaviour worth keeping gets a test in `tests/desktop/` (`scripts/desktop-test.sh`,
  docs/TAURI.md "Desktop end-to-end tests") — the same commands, written down.
- For full-surface desktop QA (every view, all 19 desktop Settings sections (20 on Android),
  overlays, and the pairwise option matrix without skipping screens), use
  `.agents/skills/desktop-qa/SKILL.md` and
  `node scripts/desktop-qa-sweep.mjs --run --name <name> --out /tmp/brulion-desktop-qa` (`app state`
  also exposes live `qaCoverage` and `layoutHealth`).

## Android

The remote control does not exist on Android. The app on an emulator or a phone is driven over adb
and the WebView's DevTools protocol with the driver of `tests/android/lib/`
(docs/TAURI.md "Android end-to-end tests" → "Driving the app as an agent").

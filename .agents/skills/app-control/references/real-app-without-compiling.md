# Running the real desktop app without compiling locally

On a memory-constrained host (such as the Raspberry Pi 4, `aarch64`, 3.7 GB RAM), never compile
Rust, Tauri, or Nix packages locally (`CLAUDE.md` "Resource limits on constrained dev machines").
CI builds the Linux desktop binary of every pull request that touches the app, and one command
fetches and runs it:

```bash
scripts/app-control.sh up --pr 942 [--size 412x915]
scripts/app-control.sh cli app state
scripts/app-control.sh shot /tmp/shot.png
scripts/app-control.sh down
```

`--pr N` (or `--run ID`, `--commit SHA`, `--branch main` for the newest build that still exists,
`--local TARBALL`) calls `scripts/ci-build.sh fetch`. `scenes … --pr N` takes the labelled pictures
of a build (SKILL.md "Scenes").

## What it does

1. **Finds the build.** `gh` (logged in: `gh auth login`; on NixOS `nix shell nixpkgs#gh`) resolves
   the pull request's head commit, finds its newest `desktop-e2e.yml` run and downloads the artifact
   `brulion-desktop-linux-<arch>` of this machine's CPU (`x86_64` or `aarch64`). The tarball holds
   `bin/brulion`, `bin/brulion-cli-rs`, `bin/dictionaries/`, `build.json` and `SHA256SUMS`; it is
   kept in `${XDG_CACHE_HOME:-~/.cache}/brulion-ci-builds/<commit>-<arch>/` (a second call is served
   from there).
2. **Checks it.** Every file against `SHA256SUMS` (a truncated or changed download is exit 1 and
   removed), `build.json`'s CPU against this machine, and the tarball's member paths. `SHA256SUMS`
   travels inside the artifact: it finds corruption, not a deliberate swap — the trust is `gh`'s
   login to this repository's Actions.
3. **Wraps it on NixOS** (`--wrap auto` when `/etc/NIXOS` exists; `--wrap yes|no` to force):
   `nix-build nix/packages/ci-app.nix` takes the runtime libraries of the release package
   (`nix/packages/desktop-runtime-inputs.nix`: WebKitGTK, GTK, libsoup, GStreamer's plugins, the
   tray library) from the nixpkgs revision `flake.lock` pins, so they come from the binary cache
   and nothing is compiled, patches the binary to them (`autoPatchelfHook` fails the build for any
   library it cannot find) and wraps it with the GSettings, GIO and GStreamer environment. It needs
   neither nix-ld nor the host's libraries. Without Nix, a binary built on Ubuntu 24.04 needs glibc
   2.39 or newer.
4. **Starts it** the way `up` always does: its own profile, notebook, Xvfb display and session bus
   (`Xvfb`, `dbus-run-session` and `setsid` on `PATH`; on a bare NixOS host
   `nix shell nixpkgs#xorg-server nixpkgs#dbus nixpkgs#nodejs_22`). The instance keeps driving with
   the `brulion-cli` of the same build.

## The desktop tests with a build of CI

`scripts/desktop-test.sh` takes any build of the app, so a file of `tests/desktop/` runs here within
minutes and nothing is compiled. `scripts/ci-build.sh fetch` prints the folder of the build:

```bash
B=$(scripts/ci-build.sh fetch --pr 942)/bin       # or --commit <sha>, --branch main
scripts/desktop-test.sh --app "$B/brulion" --cli "$B/brulion-cli-rs" --artifacts /tmp/desktop-tests \
  -- drawing-changed-elsewhere.test.mjs           # more files, --test-name-pattern '…' before them
```

- A bare NixOS host needs `Xvfb` and `dbus-run-session` on `PATH`, as in step 4 above.
- **The proof of a new test:** run it with the build of `main` first (`--branch main`): it has to fail
  there, with the message of its own assertion. The tests are of your checkout, the app is of the
  build, so this needs neither a change of the branch nor a second worktree.
- With the change it runs only once CI has built the pull request: push first, then fetch `--pr N`.
- A failed test leaves the window's picture, the app's state and its output in the `--artifacts`
  folder: look at the picture before you call a test slow.
- One heavy thing at a time on a host of 4 GB: not beside Vitest, `tsc` or a second app.

## Measured

- 2026-12-13 (Raspberry Pi 4, Brulion `0.47.0`) and 2026-12-20 (`0.53.0`): a hand-made wrapper of
  a CI `.deb` fetched 242 store paths (200.6 MiB download, 739.7 MiB unpacked), compiled nothing,
  and the app started and answered remote-control commands. That wrapper had no GStreamer plugins
  and no tray library; `ci-app-wrap.nix` has both.
- Timing of 2026-12-16..20: `Package (linux-aarch64)` took 7–13 minutes warm in `tauri-desktop.yml`
  (a release build; the pull request artifact is the debug build `desktop-e2e.yml` makes anyway).

## Traps

- Never run `eval "$(scripts/app-control.sh env)"` in the shell where you invoke
  `scripts/app-control.sh` later: `env` exports the instance's private `XDG_RUNTIME_DIR`, which
  changes where the script computes its instance folder.
- A pull request that touches none of the paths of `desktop-e2e.yml` (`src-tauri/`, `rust/crates/`,
  `web/src/`, `tests/desktop/` and the other paths the workflow names) has no build: exit 3.
  Artifacts are kept for 7 days (14 on `main`): re-run the workflow (`gh run rerun <id>`) for an old
  one. A run still building has no artifact before its pack step: exit 3 says so.
- The build is the pull request's merge commit with `main`, not the branch's head: `build.json` and
  the pictures' labels record both.

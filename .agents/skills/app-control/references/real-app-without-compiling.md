# Running the real desktop app without compiling locally

On a memory-constrained host (such as the Raspberry Pi 4, `aarch64`, 3.7 GB RAM), never compile
Rust, Tauri, or Nix packages locally (`CLAUDE.md` "Resource limits on constrained dev machines").
Fetch a prebuilt Linux `.deb` from GitHub Actions or a release and wrap it on NixOS without
compiling anything.

Measured on **2026-12-13** (Raspberry Pi 4, Brulion `0.47.0`) and again on **2026-12-20**
(Raspberry Pi 4, Brulion `0.53.0`: 242 store paths fetched, 200.6 MiB download, 739.7 MiB
unpacked, zero compilation, exit 0; the wrapped app started and answered remote-control commands).

## Steps

1. **Dispatch or pick a desktop build.**
   `tauri-desktop.yml` builds all four targets (`include_arm64` defaults to `true`) and uploads
   `dist-desktop/` for 14 days:
   - `brulion-tauri-linux-x86_64`
   - `brulion-tauri-linux-aarch64`
   - `brulion-tauri-windows-x86_64`
   - `brulion-tauri-macos-aarch64`

   ```bash
   gh workflow run tauri-desktop.yml --ref <branch>
   gh run watch <run-id>
   ```

   Timing observed in runs of 2026-12-16..20: `Package (linux-aarch64)` took 7–13 minutes; whole
   runs took 15–82 minutes depending on queue and other targets.

2. **Download the `.deb` artifact (or a release `.deb`).**

   ```bash
   # From a workflow run (use brulion-tauri-linux-x86_64 on x86_64):
   gh run download <run-id> -n brulion-tauri-linux-aarch64 -D /tmp/brulion-ci
   # Or from a published release:
   gh release download v<version> -p 'Brulion_<version>_arm64.deb' -D /tmp/brulion-ci
   ```

3. **Download `brulion-cli` from the nearest release.**
   The `tauri-desktop.yml` artifact contains no `brulion-cli`, and `scripts/app-control.sh up`
   refuses to start without one (`--cli FILE`, else `rust/target/{release,debug}/brulion-cli-rs`,
   else `brulion-cli` on `PATH`). No workflow uploads a per-branch CLI on green runs.

   ```bash
   gh release download v<version> -p 'brulion-cli-<version>-linux-aarch64.tar.gz' -D /tmp/brulion-ci
   tar -xzf /tmp/brulion-ci/brulion-cli-<version>-linux-aarch64.tar.gz -C /tmp/brulion-ci
   ```

   A released `brulion-cli` can drive a branch's app as long as the branch did not change the
   remote-control protocol.

4. **Wrap the `.deb` on NixOS using `flake.lock`'s nixpkgs (zero compilation).**
   Use the nixpkgs commit pinned in `flake.lock` (`d4f25a3e562008648d45bcf2d70bcc7422cad84e`) so
   every runtime library hits the binary cache. `mkdir -p $out` is required before `cp -r usr/* $out/`:

   ```nix
   # /tmp/brulion-ci/wrap-deb.nix
   { debPath }:
   let
     pkgs = import (builtins.fetchTarball
       "https://github.com/NixOS/nixpkgs/archive/d4f25a3e562008648d45bcf2d70bcc7422cad84e.tar.gz") {};
   in
   pkgs.stdenv.mkDerivation {
     pname = "brulion-prebuilt";
     version = "ci";
     src = debPath;
     dontUnpack = true;
     nativeBuildInputs = [ pkgs.dpkg pkgs.autoPatchelfHook pkgs.wrapGAppsHook3 ];
     buildInputs = [
       pkgs.webkitgtk_4_1
       pkgs.gtk3
       pkgs.libsoup_3
       pkgs.glib
       pkgs.glib-networking
       pkgs.gsettings-desktop-schemas
       pkgs.librsvg
       pkgs.openssl
     ];
     installPhase = ''
       runHook preInstall
       dpkg-deb -x "$src" unpacked
       mkdir -p "$out"
       cp -r unpacked/usr/* "$out/"
       runHook postInstall
     '';
   }
   ```

   Build the wrapper (fetches binary cache paths only; outputs `$out/bin/brulion`):

   ```bash
   nix-build /tmp/brulion-ci/wrap-deb.nix --arg debPath /tmp/brulion-ci/Brulion_<version>_arm64.deb -o /tmp/brulion-ci/out
   ```

   **Known limits of this minimal wrapper** (compared to `nix/packages/tauri.nix`): it omits
   GStreamer plugins (audio/video embeds in notes will not play and can terminate the WebKitGTK
   page process) and `libayatana-appindicator` (system tray). Do not use this wrapper as evidence
   for media playback or the tray.

5. **Check Linux runtime prerequisites.**
   `scripts/app-control.sh` works on Linux and macOS only. On Linux, `up` requires `Xvfb`,
   `dbus-run-session`, and `setsid` on `PATH` (not `Xvfb` alone).

6. **Start, drive, screenshot, and stop.**

   ```bash
   scripts/app-control.sh up \
     --app /tmp/brulion-ci/out/bin/brulion \
     --cli /tmp/brulion-ci/brulion-cli \
     [--size 412x915]
   scripts/app-control.sh cli app state
   scripts/app-control.sh shot /tmp/shot.png
   scripts/app-control.sh down
   ```

   **Trap:** never run `eval "$(scripts/app-control.sh env)"` in the same shell where you invoke
   `scripts/app-control.sh` later. `env` exports the instance's private `XDG_RUNTIME_DIR`, which
   changes where `scripts/app-control.sh` computes its instance directory and breaks subsequent calls.

A script that does these steps arrives with a later change.

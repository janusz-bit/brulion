# Stores and repositories: Flathub, winget, AUR, Homebrew, F-Droid

The manifests in this folder target **Brulion Tauri v2 (`v0.43.0+`)** (pure Rust + WebKitGTK / WebView2 / WKWebView + React/Vite) and are generated for each release by `scripts/store-manifests.py` from the release's `SHA256SUMS.txt`. Submitting them is the owner's part below. (Google Play and F-Droid: `docs/GOOGLE_PLAY.md`, `packaging/fdroid`.)

| store | files | what it installs |
|---|---|---|
| Flathub | `flathub/io.github.januszbit.brulion.yml` | built offline from the release source tarball and vendored crates (`brulion-<version>-rust-vendor.tar.gz`) with the GNOME 47 runtime (`webkit2gtk-4.1` & `gtk3`), Rust stable, and Node 22 SDK extensions |
| winget | `winget/manifests/j/janusz-bit/Brulion/<version>/` (4 files) | the Windows Tauri v2 Inno Setup installer (`Brulion-<version>-windows-x86_64-setup.exe`, per user, Microsoft Edge WebView2 dependency) |
| AUR | `aur/brulion-bin/PKGBUILD`, `.SRCINFO` | the x86_64 / aarch64 Tauri v2 AppImage unpacked into `/opt/brulion` (`webkit2gtk-4.1`, `gtk3`) |
| Homebrew | `homebrew/brulion.rb` | built from source with Rust and Node 22 on Linux and macOS (`brulion` + `brulion-cli`) |
| F-Droid | `fdroid/io.github.januszbit.brulion.yml` | reproducible Tauri v2 Android APK (`cargo tauri android build --apk --target aarch64`) |

`tests/scripts/tst_store_manifests.sh` validates the generator.

## After each release

```sh
gh release download v0.43.0 -R janusz-bit/brulion -p SHA256SUMS.txt
scripts/store-manifests.py --version 0.43.0 --sums SHA256SUMS.txt
git add packaging && git commit -m "Store manifests for 0.43.0"
```

Then submit the updated manifests to Flathub, `microsoft/winget-pkgs`, AUR (`brulion-bin`), and the `janusz-bit/homebrew-brulion` tap.

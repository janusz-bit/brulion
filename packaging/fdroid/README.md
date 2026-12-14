# F-Droid recipe (draft)

`io.github.januszbit.brulion.yml` is the draft of `metadata/io.github.januszbit.brulion.yml` for
[fdroiddata](https://gitlab.com/fdroid/fdroiddata), the recipe f-droid.org would build Brulion
from. **It has not been submitted**: F-Droid users install Brulion from
[Brulion's own F-Droid repository](../../docs/ANDROID.md#brulions-own-f-droid-repository), which
serves the release's signed APKs (`packaging/fdroid-repo/`, `scripts/fdroid-repo.sh`) and has
nothing to do with this file.

## What the recipe builds

The app is the pure-Rust backend with the Tauri v2 shell and the React frontend
([docs/ANDROID.md](../../docs/ANDROID.md)); the recipe builds it from source with Tauri's own
command line, without `scripts/tauri-android-build.sh`:

* **Toolchain**: `rustup` from the srclib `rustup` installs Rust with the `aarch64-linux-android`
  target, `cargo install tauri-cli` the Tauri CLI; `sdkmanager` adds the Android platform and the
  build tools, the NDK is the one of the recipe's `ndk:` line. `apt-get` brings `curl`,
  `pkg-config` and `libssl-dev` to the build server for these tools; the APK itself has no
  OpenSSL — its only native libraries are the Rust app and the NDK's C++ runtime, its TLS is
  `rustls`.
* **Frontend**: `npm --prefix web ci`, then `npm --prefix web run build` (the Vite bundle the app
  shows in the system WebView).
* **App**: `cargo tauri android init` writes the Gradle project (it is not committed), and
  `cargo tauri android build --apk --target aarch64 --ci` builds one unsigned APK for `arm64-v8a`
  — the recipe's `output:`. F-Droid signs it with its own key.
* **Store texts**: the summary, the description, the icon and the screenshots come from
  `fastlane/metadata/android/` (`en-US`, `pl`, `de`), which `scripts/check-fastlane-metadata.sh`
  checks.

## How it differs from the release's APKs

`scripts/tauri-android-build.sh`, which builds what GitHub Releases and Brulion's own repository
publish ([docs/ANDROID.md](../../docs/ANDROID.md#building-the-apk--aab)), does more than the
recipe, and the recipe does not get any of it:

* **`versionCode`.** A release's APKs have one `versionCode` per ABI, (major·1000000 + minor·1000 +
  patch)·10 + the ABI's digit, written into the Gradle project by `scripts/tauri-android-helpers.py`
  ([docs/ANDROID.md](../../docs/ANDROID.md#f-droid-and-izzyondroid)). The recipe's plain
  `cargo tauri android build` leaves Tauri's own code, major·1000000 + minor·1000 + patch, which is
  what its `versionCode:` and `CurrentVersionCode:` lines say. Decide which of the two f-droid.org
  gets before submitting: its APK and a release's APK of one version must not disagree about which
  is newer.
* **ABIs.** The recipe builds `arm64-v8a` only; a release also has `armeabi-v7a`.
* **Signature.** An APK that F-Droid builds carries F-Droid's signature, so it cannot update — or
  be updated by — an APK from GitHub Releases or from Brulion's own repository
  ([docs/ANDROID.md](../../docs/ANDROID.md#building-from-source-f-droid)).
* **The new-version check.** The recipe exports `BRULION_UPDATE_CHECK=0`, as a store's build
  should not ask GitHub for releases; the Tauri app does not read that variable yet, so the build
  still checks.

## Before submitting

Nothing in CI builds this recipe or compares it with the project, so it falls behind. Bring it up
to date first:

* the one entry under `Builds:` (`versionName`, `versionCode`, `commit`) and `CurrentVersion` /
  `CurrentVersionCode` against the version in `rust/Cargo.toml` (F-Droid's bot adds the builds of
  later tags by `AutoUpdateMode` and `UpdateCheckMode`);
* the Rust toolchain it installs against `src-tauri/rust-toolchain.toml`, the NDK and the Android
  platform against the table of prerequisites in
  [docs/ANDROID.md](../../docs/ANDROID.md#prerequisites);
* a build in F-Droid's build server container (`fdroid build`), which is the only proof that the
  recipe works there.

The file is laid out as `fdroid rewritemeta` writes it (no comments, sorted categories), so it can
be copied into fdroiddata as it is.

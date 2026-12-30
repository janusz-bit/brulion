# Brulion desktop app (Tauri v2) for Linux: React 19 + Vite frontend in web/ bundled into the
# Tauri shell in src-tauri/ backed by the pure-Rust brulion-app-shell crate (rust/crates/).
# Built through cargo-tauri.hook (`cargo tauri build --bundles deb`), which runs web/'s
# beforeBuildCommand (`npm run build`), builds the release binary, extracts the .deb usr/ tree
# (bin/brulion, .desktop entry, hicolor icons, and the bundled Hunspell dictionaries in
# lib/Brulion/dictionaries, found next to the binary by brulion-spell) into $out, and wraps
# bin/brulion with wrapGAppsHook3 — which also puts the GStreamer plugins among the build inputs
# on the wrapper's plugin path: without them a note's audio and video do not play, and WebKitGTK
# ends the page's process when one is loaded (docs/TAURI.md "Embedded audio and video on Linux").
{
  lib,
  stdenv,
  callPackage,
  makeRustPlatform,
  # The Rust pinned by rust/rust-toolchain.toml through rust-overlay (nix/packages/default.nix).
  rustToolchain,
  cargo-tauri,
  nodejs_22,
  npmHooks,
  jq,
  pkg-config,
  wrapGAppsHook3,
  desktop-file-utils,
  git,
  libayatana-appindicator,
  python3,
  tzdata,
  xdg-utils,
  npmDeps ? callPackage ./tauri-npm-deps.nix { },
}:

let
  fs = lib.fileset;

  rustPlatform = makeRustPlatform {
    cargo = rustToolchain;
    rustc = rustToolchain;
    inherit stdenv;
  };
  # Ensure cargo-tauri.hook invokes the pinned rustToolchain rather than nixpkgs' default cargo.
  tauriHook = cargo-tauri.hook.override { cargo = rustToolchain; };
  # Same Node.js major version as CI (.github/workflows/tauri*.yml).
  npmHooks' = npmHooks.override { nodejs = nodejs_22; };

  webUnitTests = fs.fileFilter (f: lib.hasInfix ".test." f.name) ../../web/src;

  webSources = fs.difference ../../web (
    fs.unions (
      [ webUnitTests ]
      ++ map fs.maybeMissing [
        ../../web/node_modules
        ../../web/dist
        ../../web/src/wasm
      ]
    )
  );

  tauriSources = fs.difference ../../src-tauri (
    fs.unions (
      map fs.maybeMissing [
        ../../src-tauri/target
        ../../src-tauri/gen
        ../../src-tauri/plugins/brulion-android/android/.tauri
        ../../src-tauri/plugins/brulion-android/android/build
      ]
    )
  );
in
rustPlatform.buildRustPackage (finalAttrs: {
  pname = "brulion-tauri";
  inherit (lib.importJSON ../../src-tauri/tauri.conf.json) version;

  src = fs.toSource {
    root = ../../.;
    fileset = fs.unions [
      webSources
      # UI fonts imported via @brulion-fonts in web/vite.config.ts.
      ../../assets/fonts/ui
      tauriSources
      # Pure-Rust workspace crates (brulion-app-shell, brulion-host, brulion-vault, ...),
      # without atrament-rs. Includes rust/crates/brulion-extensions/builtin/.
      (import ./rust-sources.nix { inherit lib; })
      # Extension reference embedded by brulion-extensions (include_str!).
      ../../docs/EXTENSIONS.md
      # Offline documentation notebooks embedded by brulion-app-shell (build.rs).
      ../../docs/guide
      # IPC contract checked by src-tauri's and brulion-android's unit tests (include_str!).
      ../../docs/TAURI.md
      # Privacy contract checked by brulion-android's unit tests (include_str!).
      ../../docs/PRIVACY.md
    ];
  };

  cargoRoot = "src-tauri";
  buildAndTestSubdir = finalAttrs.cargoRoot;
  # Vendored from src-tauri/Cargo.lock; no fixed-output Cargo hash to maintain.
  cargoLock.lockFile = ../../src-tauri/Cargo.lock;

  npmRoot = "web";
  inherit npmDeps;

  # Normalize web/package.json and web/package-lock.json root versions to "0.0.0" before
  # npmConfigHook validates the lockfile against nix/packages/tauri-npm-deps.nix and runs `npm ci`,
  # so release version bumps do not require updating the npm hash.
  postPatch = ''
    jq '.version = "0.0.0"' web/package.json > web/package.json.tmp
    mv web/package.json.tmp web/package.json
    jq '.version = "0.0.0" | .packages[""].version = "0.0.0"' \
      web/package-lock.json > web/package-lock.json.tmp
    mv web/package-lock.json.tmp web/package-lock.json
  '';

  nativeBuildInputs = [
    tauriHook
    nodejs_22
    npmHooks'.npmConfigHook
    jq
    pkg-config
    wrapGAppsHook3
    desktop-file-utils
  ];

  # The runtime libraries, listed once for this package and for nix/packages/ci-app-wrap.nix.
  buildInputs = callPackage ./desktop-runtime-inputs.nix { };

  # cargo-tauri.hook already passes `--bundles deb` on Linux; pass `--ci` and
  # `--ignore-version-mismatches` (matching .github/workflows/tauri-desktop.yml, since
  # @tauri-apps/api and the tauri crate can differ in minor version).
  tauriBuildFlags = [
    "--ci"
    "--ignore-version-mismatches"
  ];

  # Normal package installs skip checkPhase so users do not recompile the workspace a second time
  # in debug profile and run 800+ unit tests on every rebuild (full workspace tests run in
  # .github/workflows/tauri.yml, and `checks.<system>.brulion` enables `doCheck = true` for
  # `nix flake check` and .github/workflows/nix-rust.yml). postInstall still validates the .desktop
  # entry, bundled dictionaries, and notices on every build.
  doCheck = false;

  # Settings used when checkPhase is enabled (checks.<system>.brulion via overrideAttrs):
  # run the Rust workspace unit/contract tests (including IPC checks against docs/TAURI.md).
  # Debug profile avoids linking every test binary with release LTO.
  checkType = "debug";
  cargoTestFlags = [ "--workspace" ];
  # Worktree and mock ACP unit tests invoke git and python3 during checkPhase only.
  nativeCheckInputs = [
    git
    python3
  ];
  # A writable home and IANA time-zone database for the Rust tests (the sandbox's
  # /homeless-shelter is not writable and /usr/share/zoneinfo is absent, which jiff needs on Linux).
  preCheck = ''
    export HOME=$(mktemp -d)
    export TZDIR=${tzdata}/share/zoneinfo
  '';

  postInstall = ''
    desktop-file-validate $out/share/applications/*.desktop

    # The .deb's resources (bundle.resources in src-tauri/tauri.conf.json): the spelling
    # dictionaries brulion-spell looks for in <prefix>/lib/Brulion/dictionaries.
    for dict in en_US pl_PL de_DE; do
      test -s $out/lib/Brulion/dictionaries/$dict.aff
      test -s $out/lib/Brulion/dictionaries/$dict.dic
    done
    test -f $out/lib/Brulion/dictionaries/COPYING_GPLv3
    # Their licences, beside the ones that travel in that folder.
    install -Dm644 ${../../THIRD_PARTY_NOTICES.md} $out/share/doc/brulion/THIRD_PARTY_NOTICES.md
  '';

  preFixup = ''
    gappsWrapperArgs+=(
      # The tray icon backend dlopen()s libayatana-appindicator3.so.1 at run time (and
      # src-tauri/src/tray.rs probes for it first); without it Brulion runs without a tray.
      --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath [ libayatana-appindicator ]}
      # Opening links and attachments in other applications (fallback when the desktop
      # session provides no xdg-open of its own).
      --suffix PATH : ${lib.makeBinPath [ xdg-utils ]}
      # Cap glibc malloc arenas to reduce RSS fragmentation across Rust/GTK/WebKitGTK threads;
      # --set-default preserves any user override and propagates to WebKitWebProcess/NetworkProcess.
      --set-default MALLOC_ARENA_MAX 2
    )
  '';

  passthru = {
    inherit npmDeps;
  };

  meta = {
    description = "Offline-first Markdown notes: outliner + journals, calendar, reminders, calculations (Tauri v2)";
    homepage = "https://github.com/janusz-bit/brulion";
    changelog = "https://github.com/janusz-bit/brulion/releases";
    license = lib.licenses.mit;
    mainProgram = "brulion";
    platforms = lib.platforms.linux;
  };
})

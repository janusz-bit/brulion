# A Brulion desktop binary built by CI (scripts/ci-build.sh pack: bin/brulion, bin/brulion-cli-rs,
# bin/dictionaries, build.json) made runnable on NixOS without compiling anything: every runtime
# library comes from one nixpkgs (nix/packages/desktop-runtime-inputs.nix, the list of the release
# package), autoPatchelfHook points the binaries at them — and fails the build for any NEEDED
# library it cannot find — and wrapGAppsHook3 gives bin/brulion the GSettings, GIO, GStreamer and
# pixbuf environment. Needs neither nix-ld nor the host's libraries. The layout is the release
# package's (nix/packages/tauri.nix): the dictionaries in lib/Brulion/dictionaries.
{
  lib,
  stdenv,
  callPackage,
  autoPatchelfHook,
  wrapGAppsHook3,
  cargo-tauri,
  libayatana-appindicator,
  xdg-utils,
  # The unpacked tarball of `scripts/ci-build.sh pack`.
  src,
}:
stdenv.mkDerivation {
  pname = "brulion-ci-app";
  version = "ci";
  inherit src;

  dontConfigure = true;
  dontBuild = true;
  # Only the desktop app is wrapped; brulion-cli-rs needs no GUI environment.
  dontWrapGApps = true;

  nativeBuildInputs = [
    autoPatchelfHook
    wrapGAppsHook3
  ];
  buildInputs = callPackage ./desktop-runtime-inputs.nix { } ++ [
    # GStreamer's source for `asset://` addresses (the release package gets it from cargo-tauri.hook).
    cargo-tauri.gst-plugin
    # libgcc_s and libstdc++, which the binaries need.
    stdenv.cc.cc.lib
  ];

  installPhase = ''
    runHook preInstall
    install -Dm755 bin/brulion $out/bin/brulion
    install -Dm755 bin/brulion-cli-rs $out/bin/brulion-cli-rs
    mkdir -p $out/lib/Brulion
    cp -r bin/dictionaries $out/lib/Brulion/dictionaries
    install -Dm644 build.json $out/build.json
    runHook postInstall
  '';

  preFixup = ''
    gappsWrapperArgs+=(
      # The tray icon backend dlopen()s libayatana-appindicator3.so.1 at run time.
      --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath [ libayatana-appindicator ]}
      --suffix PATH : ${lib.makeBinPath [ xdg-utils ]}
      # Cap glibc malloc arenas to reduce RSS fragmentation across Rust/GTK/WebKitGTK threads;
      # --set-default preserves any user override and propagates to WebKitWebProcess/NetworkProcess.
      --set-default MALLOC_ARENA_MAX 2
    )
  '';

  postFixup = ''
    wrapGApp "$out/bin/brulion"
  '';

  meta = {
    description = "A CI-built Brulion desktop binary wrapped for NixOS (for looking at a pull request's UI)";
    mainProgram = "brulion";
    platforms = [
      "x86_64-linux"
      "aarch64-linux"
    ];
  };
}

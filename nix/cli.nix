# brulion-cli alone (packages.<system>.brulion-cli, docs/CLI.md): the command line for scripts and
# AI agents, built with BRULION_BUILD_APP=OFF — Qt's base only at run time (no Qt Quick, QML, SVG
# or Wayland), so its closure is small and it builds quickly on a Raspberry Pi. Qt's tools only
# build its Polish messages (lrelease; docs/CLI.md "Language"). The app's package
# (nix/package.nix) ships brulion-cli too.
{
  lib,
  stdenv,
  cmake,
  ninja,
  qt6,
  tzdata,
  brulion,
}:

stdenv.mkDerivation (finalAttrs: {
  pname = "brulion-cli";
  inherit (brulion) version src;

  strictDeps = true;

  nativeBuildInputs = [
    cmake
    ninja
    qt6.qttools
    # The core's Rust half and its vendored crates, as in nix/package.nix.
    brulion.rustToolchain
    brulion.rustPlatform.cargoSetupHook
  ];

  inherit (brulion) cargoDeps cargoRoot;

  buildInputs = [ qt6.qtbase ];

  # _FORTIFY_SOURCE=3 from cmake/BrulionHardening.cmake, not the wrapper's 2, and no symbol table
  # (nix/package.nix).
  inherit (brulion) hardeningDisable stripAllList;

  cmakeFlags = [
    (lib.cmakeBool "BRULION_BUILD_APP" false)
    (lib.cmakeBool "BUILD_TESTING" finalAttrs.finalPackage.doCheck)
    (lib.cmakeBool "BRULION_PACK_RELOCATIONS" true)
    (lib.cmakeBool "BRULION_RUST_OFFLINE" true)
  ];

  # QtCore only: no plugins to point it at.
  dontWrapQtApps = true;

  postPatch = ''
    patchShebangs tests
  '';

  # The Web Clipper's host manifests, as in nix/package.nix (docs/CLIPPER.md).
  postInstall = ''
    export HOME=$TMPDIR
    mkdir -p $out/lib/mozilla/native-messaging-hosts $out/share/brulion/native-messaging-hosts
    $out/bin/brulion-cli clip manifest firefox --program $out/bin/brulion-cli \
      >$out/lib/mozilla/native-messaging-hosts/io.github.januszbit.brulion.json
    $out/bin/brulion-cli clip manifest chromium --program $out/bin/brulion-cli \
      >$out/share/brulion/native-messaging-hosts/io.github.januszbit.brulion.json
  '';

  # The core and command-line tests (`brulion-cli.overrideAttrs { doCheck = true; }`).
  doCheck = false;
  preCheck = ''
    export HOME=$TMPDIR
    export QT_QPA_PLATFORM=offscreen
    export TZDIR=${tzdata}/share/zoneinfo
  '';

  # It runs: a notebook made, a capture written with a Polish date, the notebook read back, the
  # help in Polish under a Polish locale.
  doInstallCheck = true;
  installCheckPhase = ''
    runHook preInstallCheck
    export HOME=$TMPDIR
    $out/bin/brulion-cli version
    # Rust is inside (docs/RUST.md): its standard library's paths.
    grep -aqF /rustc/ $out/bin/brulion-cli
    $out/bin/brulion-cli init "$TMPDIR/Notatki"
    $out/bin/brulion-cli --vault "$TMPDIR/Notatki" --now "2026-10-14 10:30" capture "Zadzwonić jutro o 9"
    grep -q -- "- \[ \] Zadzwonić ⏰ 2026-10-15 09:00" "$TMPDIR/Notatki/journals/2026-10-14.md"
    $out/bin/brulion-cli --vault "$TMPDIR/Notatki" info >/dev/null
    # Into a file, not a pipe: grep -q stops at the first match and the help, still writing,
    # would die of SIGPIPE (a failure under pipefail).
    LANG=pl_PL.UTF-8 $out/bin/brulion-cli help >"$TMPDIR/help.txt"
    grep -q "Opcje globalne:" "$TMPDIR/help.txt"
    test -f $out/share/brulion/agent-skills/brulion/SKILL.md
    grep -qF "\"path\": \"$out/bin/brulion-cli\"" $out/lib/mozilla/native-messaging-hosts/io.github.januszbit.brulion.json
    runHook postInstallCheck
  '';

  meta = brulion.meta // {
    description = "Brulion's command line for scripts and AI agents (also an MCP server)";
    mainProgram = "brulion-cli";
  };
})

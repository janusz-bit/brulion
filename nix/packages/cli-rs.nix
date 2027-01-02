# Pure-Rust standalone brulion-cli (packages.<system>.brulion-cli, docs/CLI.md): the command line
# for scripts and AI agents (and MCP / ACP / Web Clipper host), built directly from the Rust
# workspace with zero Qt dependencies. Ships bin/brulion-cli, a bin/brulion-cli-rs compatibility
# symlink, the agent skills (share/brulion/agent-skills/{brulion,brulion-extensions}/) and the
# Web Clipper's native messaging host manifests.
{
  lib,
  stdenv,
  makeRustPlatform,
  # The Rust pinned by rust/rust-toolchain.toml through rust-overlay (nix/packages/default.nix).
  rustToolchain,
}:

let
  rustPlatform = makeRustPlatform {
    cargo = rustToolchain;
    rustc = rustToolchain;
    inherit stdenv;
  };
in
rustPlatform.buildRustPackage {
  pname = "brulion-cli";
  inherit ((lib.importTOML ../../rust/Cargo.toml).workspace.package) version;

  src = lib.fileset.toSource {
    root = ../../.;
    fileset = lib.fileset.unions [
      # The Rust workspace without atrament-rs (nix/packages/rust-sources.nix): a change in
      # atrament-rs never rebuilds brulion-cli. Includes rust/crates/brulion-extensions/builtin/.
      (import ./rust-sources.nix { inherit lib; })
      # Extension reference embedded by brulion-extensions (include_str!).
      ../../docs/EXTENSIONS.md
      # Agent skills installed into share/brulion/agent-skills/{brulion,brulion-extensions}/.
      ../../packaging/agent
    ];
  };

  cargoRoot = "rust";
  buildAndTestSubdir = "rust";
  cargoLock.lockFile = ../../rust/Cargo.lock;

  cargoBuildFlags = [
    "--package"
    "brulion-cli"
    "--bin"
    "brulion-cli-rs"
  ];

  # Full workspace unit/integration tests run in .github/workflows/rust.yml; installCheckPhase
  # exercises the built CLI end-to-end below.
  doCheck = false;

  postInstall = ''
    mv $out/bin/brulion-cli-rs $out/bin/brulion-cli
    ln -s brulion-cli $out/bin/brulion-cli-rs
    mkdir -p $out/share/brulion/agent-skills
    cp -r packaging/agent/. $out/share/brulion/agent-skills/
    find $out/share/brulion/agent-skills -type f -exec chmod 0644 {} +

    export HOME=$TMPDIR
    mkdir -p $out/lib/mozilla/native-messaging-hosts $out/share/brulion/native-messaging-hosts
    $out/bin/brulion-cli clip manifest firefox --program $out/bin/brulion-cli \
      >$out/lib/mozilla/native-messaging-hosts/io.github.januszbit.brulion.json
    $out/bin/brulion-cli clip manifest chromium --program $out/bin/brulion-cli \
      >$out/share/brulion/native-messaging-hosts/io.github.januszbit.brulion.json
  '';

  # End-to-end smoke check on a temporary notebook: version, symlink, init, natural-date capture,
  # info, help, agent skill and Web Clipper host manifests.
  doInstallCheck = true;
  installCheckPhase = ''
    runHook preInstallCheck
    export HOME=$TMPDIR
    $out/bin/brulion-cli version
    $out/bin/brulion-cli-rs version
    $out/bin/brulion-cli init "$TMPDIR/Notatki"
    $out/bin/brulion-cli --vault "$TMPDIR/Notatki" --now "2026-10-14 10:30" capture "Zadzwonić jutro o 9"
    grep -q -- "- \[ \] Zadzwonić ⏰ 2026-10-15 09:00" "$TMPDIR/Notatki/journals/2026-10-14.md"
    $out/bin/brulion-cli --vault "$TMPDIR/Notatki" info >/dev/null
    # Into a file, not a pipe: grep -q stops at the first match and the help, still writing,
    # would die of SIGPIPE (a failure under pipefail).
    $out/bin/brulion-cli help >"$TMPDIR/help.txt"
    grep -q "Global options:" "$TMPDIR/help.txt"
    test -f $out/share/brulion/agent-skills/brulion/SKILL.md
    test -f $out/share/brulion/agent-skills/brulion/references/cli-mcp-reference.md
    test -f $out/share/brulion/agent-skills/brulion-extensions/SKILL.md
    test -f $out/share/brulion/agent-skills/brulion-extensions/references/abi-v2-reference.md
    grep -qF "\"path\": \"$out/bin/brulion-cli\"" \
      $out/lib/mozilla/native-messaging-hosts/io.github.januszbit.brulion.json
    grep -qF "brulion-clipper@januszbit.github.io" \
      $out/lib/mozilla/native-messaging-hosts/io.github.januszbit.brulion.json
    grep -qF "\"path\": \"$out/bin/brulion-cli\"" \
      $out/share/brulion/native-messaging-hosts/io.github.januszbit.brulion.json
    grep -qF "chrome-extension://calcbkckojhmdfecpcohaangneahmkgg/" \
      $out/share/brulion/native-messaging-hosts/io.github.januszbit.brulion.json
    runHook postInstallCheck
  '';

  meta = {
    description = "Brulion's command line for scripts and AI agents (also an MCP server)";
    homepage = "https://github.com/janusz-bit/brulion";
    license = lib.licenses.mit;
    mainProgram = "brulion-cli";
    platforms = lib.platforms.linux;
  };
}

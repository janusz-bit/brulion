# Brulion native Linux desktop app (GTK4 + Libadwaita shell over pure-Blood libbrulion_blood.so
# and audited Rust libbrulion_platform_ffi.so): docs/NATIVE-UI.md, scripts/native-linux-pack.sh.
#
# Built 100% offline inside the Nix sandbox from three modular stages:
#   1. libbrulion_platform_ffi.so (Rust brulion-platform-ffi via rust/Cargo.lock + rustToolchain)
#   2. libbrulion_blood.so        (Blood brulion_cabi via pinned blood-toolchain + offline cache)
#   3. brulion-gtk4               (Meson + Ninja + GTK4 + Libadwaita shell linked to Blood)
#
# Ships bin/brulion (symlink to wrapped bin/brulion-gtk4), lib/libbrulion_blood.so,
# lib/libbrulion_platform_ffi.so, share/brulion-gtk4/{nocny2,papier2}.css,
# share/applications/io.github.januszbit.brulion.desktop, and the scalable hicolor SVG icon.
{
  lib,
  stdenv,
  runCommand,
  makeRustPlatform,
  # Pinned Rust toolchain matching rust/rust-toolchain.toml (nix/packages/default.nix).
  rustToolchain,
  # Pinned Blood v0.0.30 toolchain (nix/packages/blood-toolchain.nix).
  bloodToolchain,
  b3sum,
  meson,
  ninja,
  pkg-config,
  python3,
  patchelf,
  wrapGAppsHook4,
  desktop-file-utils,
  gtk4,
  libadwaita,
  glib,
  gdk-pixbuf,
  librsvg,
  gsettings-desktop-schemas,
  adwaita-icon-theme,
  hicolor-icon-theme,
  xdg-utils,
}:

let
  fs = lib.fileset;

  inherit ((lib.importTOML ../../rust/Cargo.toml).workspace.package) version;

  rustPlatform = makeRustPlatform {
    cargo = rustToolchain;
    rustc = rustToolchain;
    inherit stdenv;
  };

  # 1. Audited Rust platform FFI library (E2EE, App Lock, TLS, Luau/WASM sandboxes, HostEffects).
  libbrulionPlatformFfi = rustPlatform.buildRustPackage {
    pname = "brulion-platform-ffi";
    inherit version;

    src = fs.toSource {
      root = ../../.;
      fileset = fs.unions [
        (import ./rust-sources.nix { inherit lib; })
        # Extension reference embedded by brulion-extensions (build.rs).
        ../../docs/EXTENSIONS.md
        # Offline documentation notebooks embedded by brulion-app-shell (build.rs).
        ../../docs/guide
      ];
    };

    cargoRoot = "rust";
    buildAndTestSubdir = "rust";
    cargoLock.lockFile = ../../rust/Cargo.lock;

    cargoBuildFlags = [
      "--package"
      "brulion-platform-ffi"
      "--lib"
    ];

    nativeBuildInputs = [ patchelf ];

    # Unit and contract tests run in .github/workflows/rust.yml; the assembled GTK4 derivation
    # below exercises live Blood + Rust FFI loading in its checkPhase.
    doCheck = false;

    installPhase = ''
      runHook preInstall
      lib_path="$(find . -path '*/release/libbrulion_platform_ffi.so' -type f | head -n1)"
      test -s "$lib_path"
      install -Dm755 "$lib_path" "$out/lib/libbrulion_platform_ffi.so"
      if [ -z "$(patchelf --print-soname "$out/lib/libbrulion_platform_ffi.so")" ]; then
        patchelf --set-soname libbrulion_platform_ffi.so "$out/lib/libbrulion_platform_ffi.so"
      fi
      runHook postInstall
    '';
  };

  # 2. Offline Blood package cache populated from the pinned anomalyco/blood v0.0.30 source tree
  # with Blood's exact BLAKE3 provenance receipts (.git-*, .ws-*, .tag-*) matching blood/package.lock.
  bloodPkgCache =
    runCommand "brulion-blood-pkg-cache-${bloodToolchain.version}"
      {
        nativeBuildInputs = [
          python3
          b3sum
        ];
      }
      ''
        mkdir -p "$out"
        python3 - "${bloodToolchain.packagesSrc}" "${../../blood/package.lock}" "${bloodToolchain.sourceRev}" "$out" <<'PY'
        import pathlib
        import re
        import shutil
        import subprocess
        import sys

        blood_src = pathlib.Path(sys.argv[1])
        lock_file = pathlib.Path(sys.argv[2])
        expected_commit = sys.argv[3]
        cache_dir = pathlib.Path(sys.argv[4])
        official_url = "https://github.com/anomalyco/blood.git"

        def varint(n: int) -> bytes:
            out = bytearray()
            while n >= 128:
                out.append((n & 127) | 128)
                n >>= 7
            out.append(n)
            return bytes(out)

        def pack_strs(items: list[str]) -> bytes:
            out = bytearray(varint(len(items)))
            for s in items:
                b = s.encode("utf-8")
                out.extend(varint(len(b)))
                out.extend(b)
            return bytes(out)

        def b3_derive(domain: str, data: bytes) -> str:
            return subprocess.run(
                ["b3sum", "--derive-key", domain, "--no-names", "-"],
                input=data,
                capture_output=True,
                check=True,
            ).stdout.decode().strip()

        def ignore_nested_pkgs(cur: str, names: list[str]) -> list[str]:
            cur_p = pathlib.Path(cur)
            return [
                n for n in names
                if (cur_p / n).is_dir() and (cur_p / n / "package.blood").exists()
            ]

        text = lock_file.read_text(encoding="utf-8")
        blocks = text.split("LockedDep {")[1:]
        if not blocks:
            raise SystemExit("blood/package.lock contains no LockedDep entries")

        for block in blocks:
            def field(name: str) -> str:
                m = re.search(rf"{name}:\s*\"([^\"]+)\"", block)
                return m.group(1) if m else ""

            name = field("name")
            url = field("url")
            commit = field("commit")
            ref = field("ref")
            path = field("path")
            h = field("hash")

            if url != official_url:
                raise SystemExit(f"Unsupported Blood dep URL for {name}: {url!r}")
            if commit != expected_commit:
                raise SystemExit(
                    f"blood/package.lock commit mismatch for {name}: {commit} != {expected_commit} "
                    "(update nix/packages/blood-toolchain.nix)"
                )
            if not h.startswith("blake3:") or not path:
                raise SystemExit(f"Malformed lock entry for {name}")

            hex_hash = h.removeprefix("blake3:")
            src_pkg = blood_src / path
            if not src_pkg.is_dir():
                raise SystemExit(f"Missing Blood package directory {src_pkg}")

            shutil.copytree(src_pkg, cache_dir / hex_hash, ignore=ignore_nested_pkgs)

            gid = b3_derive("blood.pkg.git.v2", pack_strs([url, commit, path, h]))
            (cache_dir / f".git-{gid}").write_text(gid, encoding="utf-8")

            wid = b3_derive("blood.pkg.ws-member.v2", pack_strs([url, commit, name]))
            (cache_dir / f".ws-{wid}").write_text(f"{wid}\n{path}\n", encoding="utf-8")

            if ref.startswith("refs/tags/"):
                tid = b3_derive("blood.pkg.tag.v1", pack_strs([url, ref, commit]))
                (cache_dir / f".tag-{tid}").write_text(tid, encoding="utf-8")
        PY
      '';

  # 3. Pure-Blood C11 ABI library (`libbrulion_blood.so`).
  libbrulionBlood = stdenv.mkDerivation {
    pname = "libbrulion-blood";
    inherit version;

    src = fs.toSource {
      root = ../../blood;
      fileset = fs.unions [
        ../../blood/workspace.blood
        ../../blood/package.lock
        ../../blood/packages
      ];
    };

    nativeBuildInputs = [
      bloodToolchain
      patchelf
    ];

    dontConfigure = true;

    buildPhase = ''
      runHook preBuild
      export HOME="$TMPDIR/home"
      export XDG_CACHE_HOME="$TMPDIR/home/.cache"
      mkdir -p "$HOME/.cache" "$TMPDIR/db"
      # Blood requires BLOOD_PKG_CACHE to be owned by the invoking user (geteuid()); copy the
      # read-only Nix store cache into $TMPDIR so ownership checks pass inside the Nix sandbox.
      cp -r "${bloodPkgCache}" "$TMPDIR/blood-pkg-cache"
      chmod 700 "$TMPDIR/blood-pkg-cache"
      export BLOOD_OFFLINE=1
      export BLOOD_TOOLCHAIN=local
      export BLOOD_PKG_CACHE="$TMPDIR/blood-pkg-cache"
      blood --frozen --db "$TMPDIR/db" build brulion_cabi --emit cdylib --opt=2 -o libbrulion_blood.so
      runHook postBuild
    '';

    installPhase = ''
      runHook preInstall
      install -Dm755 libbrulion_blood.so "$out/lib/libbrulion_blood.so"
      patchelf --set-soname libbrulion_blood.so "$out/lib/libbrulion_blood.so"
      runHook postInstall
    '';
  };
in
stdenv.mkDerivation {
  pname = "brulion-gtk4";
  inherit version;

  src = fs.toSource {
    root = ../../blood/native-shells/linux-gtk4;
    fileset = ../../blood/native-shells/linux-gtk4;
  };

  nativeBuildInputs = [
    meson
    ninja
    pkg-config
    glib
    wrapGAppsHook4
    desktop-file-utils
  ];

  buildInputs = [
    gtk4
    libadwaita
    glib
    gdk-pixbuf
    librsvg
    gsettings-desktop-schemas
    adwaita-icon-theme
    hicolor-icon-theme
    libbrulionBlood
    libbrulionPlatformFfi
  ];

  mesonFlags = [
    "-Dbuild_gui=enabled"
    "-Dbrulion_blood_libdir=${libbrulionBlood}/lib"
  ];

  # Run the headless C11 controller test live against both libbrulion_blood.so and audited Rust
  # libbrulion_platform_ffi.so inside the pure Nix sandbox.
  doCheck = true;
  checkPhase = ''
    runHook preCheck
    export HOME="$TMPDIR/check-home"
    mkdir -p "$HOME"
    LD_LIBRARY_PATH="${libbrulionBlood}/lib:${libbrulionPlatformFfi}/lib''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
      BRULION_RUST_FFI_LIB="${libbrulionPlatformFfi}/lib/libbrulion_platform_ffi.so" \
      meson test --print-errorlogs gtk_controller_live_cabi
    runHook postCheck
  '';

  postInstall = ''
    mkdir -p "$out/lib" "$out/share/applications" "$out/share/icons/hicolor/scalable/apps"

    # Expose both runtime libraries directly in $out/lib so $ORIGIN/../lib RPATH, LD_LIBRARY_PATH,
    # and BRULION_RUST_FFI_LIB resolve cleanly on NixOS without nix-ld.
    ln -s "${libbrulionBlood}/lib/libbrulion_blood.so" "$out/lib/libbrulion_blood.so"
    ln -s "${libbrulionPlatformFfi}/lib/libbrulion_platform_ffi.so" "$out/lib/libbrulion_platform_ffi.so"

    # Verify Nocny 2 / Papier 2 stylesheets installed by Meson.
    test -s "$out/share/brulion-gtk4/nocny2.css"
    test -s "$out/share/brulion-gtk4/papier2.css"

    install -Dm644 "${../../assets/logo.svg}" \
      "$out/share/icons/hicolor/scalable/apps/io.github.januszbit.brulion.svg"
    install -Dm644 "${../../THIRD_PARTY_NOTICES.md}" \
      "$out/share/doc/brulion/THIRD_PARTY_NOTICES.md"

    cat > "$out/share/applications/io.github.januszbit.brulion.desktop" <<'EOF'
    [Desktop Entry]
    Type=Application
    Name=Brulion
    GenericName=Notes
    GenericName[pl]=Notatki
    Comment=Offline-first Markdown notes (native GTK4 / Blood shell)
    Comment[pl]=Notatki w Markdown, także offline (natywna powłoka GTK4 / Blood)
    Exec=brulion %U
    Icon=io.github.januszbit.brulion
    Terminal=false
    Categories=Office;Utility;
    StartupNotify=true
    StartupWMClass=io.github.januszbit.Brulion
    Keywords=notes;markdown;outliner;journal;calendar;reminders;tasks;wiki;
    Keywords[pl]=notatki;markdown;konspekt;dziennik;kalendarz;przypomnienia;zadania;wiki;
    EOF
    desktop-file-validate "$out/share/applications/io.github.januszbit.brulion.desktop"
  '';

  # Wrap bin/brulion-gtk4 explicitly and symlink bin/brulion -> brulion-gtk4 so there is a single
  # clean GApps wrapper and programs.brulion (`lib.getExe`) resolves to $out/bin/brulion.
  dontWrapGApps = true;

  preFixup = ''
    gappsWrapperArgs+=(
      --set-default BRULION_RUST_FFI_LIB "$out/lib/libbrulion_platform_ffi.so"
      --set-default BRULION_GTK4_CSS_DIR "$out/share/brulion-gtk4"
      --prefix XDG_DATA_DIRS : "${adwaita-icon-theme}/share:${hicolor-icon-theme}/share"
      --prefix LD_LIBRARY_PATH : "$out/lib"
      --suffix PATH : "${lib.makeBinPath [ xdg-utils ]}"
    )
  '';

  postFixup = ''
    wrapGApp "$out/bin/brulion-gtk4"
    ln -s brulion-gtk4 "$out/bin/brulion"
  '';

  passthru = {
    inherit
      bloodToolchain
      bloodPkgCache
      libbrulionBlood
      libbrulionPlatformFfi
      ;
    # brulion-gtk4 does not yet register a --hidden CLI option on AdwApplication;
    # programs.brulion.autostart reads this so login autostart launches cleanly.
    autostartArgs = [ ];
  };

  meta = {
    description = "Offline-first Markdown notes: outliner + journals, calendar, reminders, calculations (native Linux GTK4 / Libadwaita shell)";
    homepage = "https://github.com/janusz-bit/brulion";
    changelog = "https://github.com/janusz-bit/brulion/releases";
    license = lib.licenses.mit;
    mainProgram = "brulion";
    platforms = bloodToolchain.meta.platforms;
  };
}

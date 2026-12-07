{
  description = "Brulion — offline-first Markdown notes (outliner + journals, calendar, reminders) in C++/Qt";

  # Pinned by flake.lock (the same nixpkgs revision as the developer's NixOS system).
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  # Rust's official builds, the version rust/rust-toolchain.toml pins (docs/RUST.md, Phase 0).
  inputs.rust-overlay = {
    url = "github:oxalica/rust-overlay";
    inputs.nixpkgs.follows = "nixpkgs";
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
    }:
    let
      inherit (nixpkgs) lib;

      # The one Rust of every build (docs/RUST.md, Phase 0): the version and components
      # rust/rust-toolchain.toml names, from rust-overlay, with the standard libraries of `targets`
      # besides the host's (Rust's target names: "aarch64-linux-android", …).
      rustToolchain =
        pkgs: targets:
        let
          toolchain = (rust-overlay.lib.mkRustBin { } pkgs).fromRustupToolchain (
            (lib.importTOML ./rust/rust-toolchain.toml).toolchain // { inherit targets; }
          );
        in
        # Its programs without the C compiler rust-overlay propagates with them (nixpkgs' default,
        # GCC), which came first on PATH and made `cc` GCC in the dev shell: Cargo links build
        # scripts with the `cc` of the build, Clang here (brulionStdenv; the Nix builds' linker is
        # set by rustPlatform.cargoSetupHook). rustc finds its standard libraries through the
        # links, in the toolchain itself.
        pkgs.runCommand toolchain.name
          {
            passthru = {
              inherit toolchain;
              inherit (toolchain) targetPlatforms tier1TargetPlatforms badTargetPlatforms;
            };
          }
          ''
            mkdir -p $out/bin
            ln -s ${toolchain}/bin/* $out/bin/
          '';
      # The dev shell's: every target a build of Brulion compiles Rust for — Linux (x86_64,
      # aarch64), Android's three ABIs (scripts/android-build.sh, nix/android.nix), Windows (MSVC;
      # its build runs on Windows, here only `cargo check --target`) and the browser (Emscripten:
      # scripts/wasm-build.sh; wasm-bindgen / src-wasm: wasm32-unknown-unknown).
      rustDevTargets = [
        "x86_64-unknown-linux-gnu"
        "aarch64-unknown-linux-gnu"
        "aarch64-linux-android"
        "armv7-linux-androideabi"
        "x86_64-linux-android"
        "x86_64-pc-windows-msvc"
        "wasm32-unknown-emscripten"
        "wasm32-unknown-unknown"
      ];

      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = f: lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});

      # The compiler of the Linux builds here: nixpkgs' Clang over GCC's libstdc++ (clangStdenv; the
      # C++ library Qt uses), linking with LLVM's lld instead of GNU ld — three times faster links,
      # and identical code folded (cmake/BrulionSize.cmake: --icf=safe; docs/PERFORMANCE.md "Build
      # times").
      brulionStdenv =
        pkgs:
        pkgs.overrideCC pkgs.clangStdenv (
          pkgs.clangStdenv.cc.override { bintools = pkgs.llvmPackages.bintools; }
        );

      # The Android SDK and NDK are unfree: a nixpkgs that allows them (and accepts the Android
      # SDK license), used for the Android packages only.
      androidPkgs =
        system:
        import nixpkgs {
          inherit system;
          config = {
            android_sdk.accept_license = true;
            allowUnfreePredicate =
              pkg: lib.hasPrefix "https://developer.android.com/" (pkg.meta.homepage or "");
          };
        };

      # Android (x86_64-linux only): an unsigned release APK per ABI, nix/android.nix.
      androidPackages =
        system:
        let
          pkgs = androidPkgs system;
          apk =
            args:
            pkgs.callPackage ./nix/android.nix (
              args
              // {
                inherit (self.packages.${system}.brulion) version;
                # Rust for the APK's ABI (nix/android.nix: rustTarget).
                rustToolchain = rustToolchain pkgs [
                  {
                    "arm64-v8a" = "aarch64-linux-android";
                    "armeabi-v7a" = "armv7-linux-androideabi";
                    "x86_64" = "x86_64-linux-android";
                    "x86" = "i686-linux-android";
                  }
                  .${args.abi or "arm64-v8a"}
                ];
              }
            );
        in
        {
          brulion-android = apk { abi = "arm64-v8a"; };
          brulion-android-x86_64 = apk { abi = "x86_64"; };
          # The arm64-v8a APK and an Android App Bundle (.aab).
          brulion-android-aab = apk {
            abi = "arm64-v8a";
            withAab = true;
          };
          # The app for Google Play (docs/GOOGLE_PLAY.md): its APK and AAB, arm64-v8a.
          brulion-android-play = apk {
            abi = "arm64-v8a";
            googlePlay = true;
          };
          # Search by meaning: the embedding model's speed on a phone (nix/android/embedbench.nix).
          embedbench-android = pkgs.callPackage ./nix/android/embedbench.nix { };
        };
    in
    {
      # nix build .#brulion                 desktop app (Qt; also the default; with bin/brulion-cli)
      # nix build .#brulion-tauri           desktop app (Tauri v2 + pure-Rust brulion-app-shell)
      # nix build .#brulion-cli             pure-Rust command line (zero Qt; alias: .#brulion-cli-rs)
      # nix build .#brulion-cli-qt          legacy C++/Qt command line
      # nix build .#brulion-android         Android APK, arm64-v8a, unsigned (x86_64-linux hosts)
      # nix build .#brulion-android-x86_64  Android APK for the emulator, unsigned
      # nix build .#brulion-android-aab     arm64-v8a APK + Android App Bundle, unsigned
      # nix build .#brulion-android-play    the app for Google Play: APK + AAB, unsigned (docs/GOOGLE_PLAY.md)
      # nix run .#brulion-android-sign -- result/*.apk   signs an APK with the release key
      packages = forAllSystems (
        pkgs:
        rec {
          # Built with Clang (brulionStdenv: nixpkgs' Clang over GCC's libstdc++, the one Qt uses,
          # and lld): a smaller app and command line than with GCC, the same speed, and the
          # compiler of the Android, browser and macOS builds (docs/PERFORMANCE.md "GCC or Clang").
          brulion = pkgs.callPackage ./nix/package.nix {
            stdenv = brulionStdenv pkgs;
            rustToolchain = rustToolchain pkgs [ ];
          };
          default = brulion;
          # Pure-Rust standalone command line (zero Qt dependencies; ships bin/brulion-cli and
          # the bin/brulion-cli-rs compatibility symlink).
          brulion-cli = pkgs.callPackage ./nix/cli-rs.nix {
            rustToolchain = rustToolchain pkgs [ ];
          };
          brulion-cli-rs = brulion-cli;
          # Legacy C++/Qt command line kept during the Phase 9 transition.
          brulion-cli-qt = pkgs.callPackage ./nix/cli.nix {
            inherit brulion;
            stdenv = brulionStdenv pkgs;
          };
          # Tauri v2 desktop app (Linux: React 19 frontend + pure-Rust brulion-app-shell).
          brulion-tauri = pkgs.callPackage ./nix/tauri.nix {
            rustToolchain = rustToolchain pkgs [ ];
          };
          brulion-android-sign = pkgs.callPackage ./nix/android/sign.nix { };
          # The dev shell's Rust (every target): what scripts/android-build.sh and
          # scripts/wasm-build.sh take on NixOS (`nix shell .#rust-toolchain`).
          rust-toolchain = rustToolchain pkgs rustDevTargets;
        }
        // lib.optionalAttrs (pkgs.stdenv.hostPlatform.system == "x86_64-linux") (
          androidPackages pkgs.stdenv.hostPlatform.system
        )
      );

      # nix run .#brulion-cli -- --vault ~/Notatki task list   the command line (docs/CLI.md)
      # nix run .#brulion-tauri                                desktop app (Tauri v2)
      apps = forAllSystems (pkgs: {
        brulion-cli = {
          type = "app";
          program = lib.getExe self.packages.${pkgs.stdenv.hostPlatform.system}.brulion-cli;
          meta.description = "Brulion's command line for scripts and AI agents (brulion-cli mcp: MCP server)";
        };
        brulion-cli-rs = {
          type = "app";
          program = lib.getExe self.packages.${pkgs.stdenv.hostPlatform.system}.brulion-cli-rs;
          meta.description = "Brulion's pure-Rust command line for scripts and AI agents (alias of brulion-cli)";
        };
        brulion-tauri = {
          type = "app";
          program = lib.getExe self.packages.${pkgs.stdenv.hostPlatform.system}.brulion-tauri;
          meta.description = "Brulion desktop app (Tauri v2)";
        };
      });

      # pkgs.brulion, pkgs.brulion-cli (pure Rust), pkgs.brulion-cli-qt and pkgs.brulion-tauri
      # built with the nixpkgs of whoever applies the overlay.
      overlays.default = final: _prev: {
        brulion = final.callPackage ./nix/package.nix {
          stdenv = brulionStdenv final;
          rustToolchain = rustToolchain final [ ];
        };
        brulion-cli = final.callPackage ./nix/cli-rs.nix {
          rustToolchain = rustToolchain final [ ];
        };
        brulion-cli-rs = final.brulion-cli;
        brulion-cli-qt = final.callPackage ./nix/cli.nix { stdenv = brulionStdenv final; };
        brulion-tauri = final.callPackage ./nix/tauri.nix {
          rustToolchain = rustToolchain final [ ];
        };
      };

      # programs.brulion (desktop app, autostart in the tray) and services.brulion-web (the
      # browser version behind nginx): docs/NIXOS.md.
      nixosModules = {
        default = import ./nix/module.nix { inherit self; };
        brulion = self.nixosModules.default;
      };

      devShells = forAllSystems (pkgs: {
        # The packages' compiler: `cc` / `c++` are Clang, linking with lld (scripts/dev-build.sh).
        default = pkgs.mkShell.override { stdenv = brulionStdenv pkgs; } {
          inputsFrom = [ self.packages.${pkgs.stdenv.hostPlatform.system}.brulion ];
          packages =
            with pkgs;
            [
              # (First: it wins over the package's own Rust, which has the host's target only.)
              self.packages.${pkgs.stdenv.hostPlatform.system}.rust-toolchain
              # Crates' licenses and sources (rust/deny.toml; ctest's rust_deny, CI's lint job).
              cargo-deny
              ccache
              clang-tools
              gdb
              wgpu-native # webgpu.h + libwgpu_native: Atrament's standalone WebGPU renderer (src/atrament/gpu)
              wgpu-native.dev
              # poppler-qt6: the PDF backend a build of this shell takes with
              # -DBRULION_PDF_BACKEND=poppler (the package's own is PDFium: nix/package.nix).
              kdePackages.poppler
              llama-cpp-vulkan # embedbench on the GPU (scripts/semantic/embedbench, docs/SEMANTIC.md); the app builds its own (3rdparty/llama)
              qt6.qttools
              nixfmt
            ]
            # Headless compositors for Atrament's Wayland platform's tests (tests/atrament/wayland):
            # weston (no seat) and sway, whose seat takes the tests' virtual pointer, keyboard and
            # input method; wl-clipboard, another client's copy and paste; fcitx5, a real input method.
            ++ lib.optionals pkgs.stdenv.hostPlatform.isLinux [
              sway
              weston
              wl-clipboard
              fcitx5
              xvfb # (Atrament's X11 platform's tests: tests/atrament/x11)
            ];
          # Run the unwrapped binaries from ./build: point Qt at the plugins/QML modules.
          QT_PLUGIN_PATH = lib.makeSearchPath pkgs.qt6.qtbase.qtPluginPrefix (
            with pkgs.qt6;
            [
              qtbase
              qtdeclarative
              qtsvg
              qtwayland
              # (the package's own, nix/multimedia.nix: its FFmpeg plugin)
              self.packages.${pkgs.stdenv.hostPlatform.system}.brulion.qtmultimedia
            ]
          );
          QML_IMPORT_PATH = lib.makeSearchPath pkgs.qt6.qtbase.qtQmlPrefix [
            pkgs.qt6.qtdeclarative
            self.packages.${pkgs.stdenv.hostPlatform.system}.brulion.qtmultimedia
          ];
          # Hunspell's dictionaries for the spell checking of ./build (the package compiles their
          # store paths in instead: nix/package.nix).
          DICPATH = lib.concatMapStringsSep ":" (
            d: "${d}/share/hunspell"
          ) self.packages.${pkgs.stdenv.hostPlatform.system}.brulion.spellDictionaries;
          # Tesseract and its English and Polish models for the OCR of ./build (the package compiles
          # these store paths in instead: nix/package.nix; src/platform/ocr_tesseract.cpp loads the
          # library at run time).
          BRULION_TESSERACT_LIBRARY = "${
            self.packages.${pkgs.stdenv.hostPlatform.system}.brulion.tesseract
          }/lib/libtesseract.so.5";
          BRULION_TESSDATA_DIR = self.packages.${pkgs.stdenv.hostPlatform.system}.brulion.tessdata;
          # llama.cpp's sources for the model on the device (cmake/BrulionLocalAi.cmake: a build
          # configured in this shell compiles them in; 3rdparty/llama/pin.json names the release).
          BRULION_LLAMA_SOURCE_DIR = self.packages.${pkgs.stdenv.hostPlatform.system}.brulion.llamaSrc;
          # whisper.cpp's sources for speech recognition (cmake/BrulionSpeech.cmake: over that
          # llama.cpp's ggml; 3rdparty/whisper/pin.json names the release).
          BRULION_WHISPER_SOURCE_DIR = self.packages.${pkgs.stdenv.hostPlatform.system}.brulion.whisperSrc;
          # With the fortify hardening nixpkgs' compiler wrapper puts -O2 (and _FORTIFY_SOURCE=2) in
          # front of every compile, so a Debug build of this shell was an -O2 one: twice the compile
          # time, five times for the C++ of the QML, and code a debugger cannot follow. Without it the
          # build type decides, as with any other compiler: Debug -O0, Release -O3 with
          # _FORTIFY_SOURCE=3 from cmake/BrulionHardening.cmake (docs/PERFORMANCE.md "Build times").
          hardeningDisable = [
            "fortify"
            "fortify3"
          ];
          # AT-SPI for Atrament's Linux platforms' tests (tests/atrament/freedesktop/tst_atrament_atspi):
          # pyatspi as Orca reads the tree, at-spi2-core's bus launcher and registry.
          BRULION_PYATSPI_PYTHON = "${
            pkgs.python3.withPackages (ps: [
              ps.pyatspi
              ps.pygobject3
            ])
          }/bin/python3";
          BRULION_ATSPI_CORE = pkgs.at-spi2-core;
          GI_TYPELIB_PATH = lib.makeSearchPath "lib/girepository-1.0" [
            pkgs.at-spi2-core
            pkgs.gobject-introspection
            pkgs.glib
          ];
          shellHook = ''
            export CMAKE_GENERATOR=Ninja
            export CMAKE_CXX_COMPILER_LAUNCHER=ccache
          '';
        };
      });

      # `nix fmt`: every .nix file of the repository.
      formatter = forAllSystems (pkgs: pkgs.nixfmt-tree);

      checks = forAllSystems (
        pkgs:
        let
          inherit (pkgs.stdenv.hostPlatform) system;
        in
        {
          # Builds the app (no unit tests: doCheck = false) and checks the desktop file/AppStream data;
          # the command line alone runs a capture on a notebook of its own.
          inherit (self.packages.${system}) brulion brulion-cli;

          # The whole ctest suite, in the build sandbox (`nix build .#checks.<system>.tests -L`).
          tests = self.packages.${system}.brulion.overrideAttrs { doCheck = true; };

          # The NixOS module evaluates; its nginx config and autostart entry build.
          nixos-module = import ./nix/tests/module-eval.nix {
            inherit pkgs lib nixpkgs;
            module = self.nixosModules.default;
          };

          # The .nix files are formatted (`nix fmt`).
          nixfmt =
            pkgs.runCommand "brulion-nixfmt"
              {
                nativeBuildInputs = [ pkgs.nixfmt ];
                src = lib.fileset.toSource {
                  root = ./.;
                  fileset = lib.fileset.fileFilter (file: file.hasExt "nix") ./.;
                };
              }
              ''
                cd "$src"
                find . -name '*.nix' -print0 | xargs -0 nixfmt --check
                touch "$out"
              '';
        }
        # services.brulion-web and programs.brulion in a VM (needs KVM; x86_64 only, so the
        # Raspberry Pi and the aarch64 CI runner skip it).
        // lib.optionalAttrs (system == "x86_64-linux") {
          web-vm = import ./nix/tests/web-vm.nix {
            inherit pkgs;
            module = self.nixosModules.default;
          };
        }
      );
    };
}

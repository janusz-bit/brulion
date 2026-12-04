#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Builds Brulion's Linux AppImage for the architecture of this machine (x86_64 or aarch64):
# Qt 6.12.0 from aqt, a CMake Release build + unit tests, `cmake --install` into an AppDir,
# then linuxdeploy + linuxdeploy-plugin-qt bundle Qt (libraries; xcb, Wayland and offscreen
# platform plugins; the QML modules that src/app/qml imports) and pack the AppImage. Spell checking:
# the system's Hunspell (libhunspell-dev, bundled by linuxdeploy) with the Polish and English
# dictionaries of hunspell-pl and hunspell-en-us in usr/share/hunspell (docs/UI.md "Spell checking").
# The model on the device, search by meaning and speech recognition (docs/EXTENSIONS.md "AI"): the
# pinned llama.cpp and whisper.cpp (3rdparty/llama, 3rdparty/whisper; scripts/llama-source.sh
# downloads and checks them) compiled in, their plugins and libraries in usr/lib/brulion, which
# linuxdeploy leaves as it is (none of them copied into usr/lib); the check below loads them from
# the packed AppImage (`brulion cli version --plugins`) and sees that the app's start loads none.
# Idempotent: re-running reuses the build directory, Qt and the downloaded tools; ccache, when it
# is on PATH, compiles what did not change from its cache.
#
# An AppImage runs on distributions whose glibc is at least as new as the build machine's, so
# build on an old distribution: x86_64 in an ubuntu:22.04 container (glibc 2.35; Qt 6.11's
# x86_64 binaries need 2.34), aarch64 on Ubuntu 24.04 (Qt's arm64 binaries need glibc 2.38).
# CI: .github/workflows/appimage.yml. Locally with podman (or docker), from the repository root:
#   podman run --rm -v "$PWD:/src:Z" -w /src docker.io/library/ubuntu:22.04 \
#     bash -c 'scripts/appimage-build.sh --install-deps && scripts/appimage-build.sh'
# Not on NixOS itself (the binaries would point into /nix/store): NixOS uses `nix build .#brulion`.
#
# Usage: scripts/appimage-build.sh [--install-deps | --help]
#   --install-deps   install the build dependencies with apt-get (Debian/Ubuntu; sudo when not
#                    root) and the Rust of rust/rust-toolchain.toml with rustup (~/.cargo:
#                    scripts/rust-setup.sh), and exit
#
# Environment (all optional):
#   QT_VERSION              Qt version (default 6.12.0)
#   QT_ROOT                 aqt install root (default ~/.cache/brulion-qt), shared with
#                           scripts/android-build.sh and scripts/wasm-build.sh
#   QT_DIR                  desktop Qt (default $QT_ROOT/$QT_VERSION/gcc_64, on aarch64 .../gcc_arm64);
#                           installed with aqt when missing
#   BUILD_DIR               build directory (default build-appimage)
#   DIST_DIR                output directory (default dist-appimage)
#   JOBS                    parallel compile jobs (default: all cores)
#   BRULION_WERROR          ON (default) = warnings in Brulion's own code are errors
#   BRULION_APPIMAGE_TESTS  1 (default) = run the unit tests (ctest) before packaging
#   LINUXDEPLOY_DIR         where linuxdeploy is downloaded (default ~/.cache/brulion-linuxdeploy)
#   LDAI_UPDATE_INFORMATION AppImage update information (e.g. gh-releases-zsync|owner|repo|latest|
#                           Brulion-*-x86_64.AppImage.zsync); also writes the .zsync file (needs
#                           zsyncmake, from the zsync package)
#   BRULION_LOCAL_AI        OFF = an AppImage without the model on the device, search by meaning
#                           and transcripts (no llama.cpp, no whisper.cpp; default: with them)
#   BRULION_LLAMA_SOURCE_DIR, BRULION_WHISPER_SOURCE_DIR
#                           the sources of llama.cpp and whisper.cpp, the releases pinned in
#                           3rdparty/llama/pin.json and 3rdparty/whisper/pin.json (default:
#                           scripts/llama-source.sh downloads them into BRULION_LLAMA_DIR,
#                           ~/.cache/brulion-llama)
#
# Output: dist-appimage/Brulion-<version>-<arch>.AppImage, with update information also
# dist-appimage/Brulion-<version>-<arch>.AppImage.zsync (publish both in the same release).
# On GitHub Actions also written to $GITHUB_OUTPUT as `appimage` and `version`.
set -euo pipefail

ROOT=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
SCRIPT="$ROOT/scripts/$(basename -- "${BASH_SOURCE[0]}")"
cd "$ROOT"

info() { printf '\n\033[1;36m==> %s\033[0m\n' "$*"; }
die() {
  if [[ -n ${GITHUB_ACTIONS:-} ]]; then echo "::error::$*"; fi
  printf '\033[1;31merror:\033[0m %s\n' "$*" >&2
  exit 1
}

QT_VERSION=${QT_VERSION:-6.12.0}
AQT_VERSION=3.3.0
CMAKE_MIN=3.24
# linuxdeploy releases (tags) and the SHA-256 of their AppImages. Bump together.
LINUXDEPLOY_TAG=1-alpha-20251107-1
LINUXDEPLOY_QT_TAG=1-alpha-20250213-1
declare -A SHA256=(
  [linuxdeploy-x86_64.AppImage]=c20cd71e3a4e3b80c3483cef793cda3f4e990aca14014d23c544ca3ce1270b4d
  [linuxdeploy-aarch64.AppImage]=620095110d693282b8ebeb244a95b5e911cf8f65f76c88b4b47d16ae6346fcff
  [linuxdeploy-plugin-qt-x86_64.AppImage]=15106be885c1c48a021198e7e1e9a48ce9d02a86dd0a1848f00bdbf3c1c92724
  [linuxdeploy-plugin-qt-aarch64.AppImage]=bf1c24aff6d749b5cf423afad6f15abd4440f81dec1aab95706b25f6667cdcf1
)

ARCH=$(uname -m)
case $ARCH in
  x86_64) qt_subdir=gcc_64 aqt_host=linux aqt_arch=linux_gcc_64 ;;
  aarch64) qt_subdir=gcc_arm64 aqt_host=linux_arm64 aqt_arch=linux_gcc_arm64 ;;
  *) die "unsupported architecture $ARCH (x86_64 or aarch64)" ;;
esac

# Whether apt can install the package: `apt-cache show` also succeeds for a name another package
# only refers to (Ubuntu 22.04's clang-18), which has nothing to install.
# (grep reads all of it: `grep -q` could end the pipe early, a failure under pipefail.)
installable() {
  apt-cache policy "$1" 2>/dev/null | grep -E '^ *Candidate: [^(]' >/dev/null
}

install_deps() {
  command -v apt-get >/dev/null || die "--install-deps supports Debian/Ubuntu (apt-get) only"
  local sudo=()
  ((EUID == 0)) || sudo=(sudo)
  export DEBIAN_FRONTEND=noninteractive
  "${sudo[@]}" apt-get update -q
  local packages=(
    # build tools (python3-venv: aqtinstall, and CMake >= 3.24 on Ubuntu 22.04; ccache: a rebuild
    # compiles only what changed — CI keeps its cache)
    build-essential git curl ca-certificates file zstd zsync xz-utils python3 python3-venv ninja-build ccache
    # time zone database: the tests pin TZ=Europe/Warsaw (minimal containers ship without it)
    tzdata
    # needed to compile against Qt Gui
    libgl-dev libegl-dev libopengl-dev libxkbcommon-dev libvulkan-dev
    # libraries of Qt and of the xcb/Wayland platform plugins, bundled by linuxdeploy
    libfontconfig1 libfreetype6 libdbus-1-3 libglib2.0-0 libgssapi-krb5-2 libbrotli1 libzstd1
    libx11-6 libx11-xcb1 libxcb1 libxcb-cursor0 libxcb-glx0 libxcb-icccm4 libxcb-image0
    libxcb-keysyms1 libxcb-randr0 libxcb-render0 libxcb-render-util0 libxcb-shape0 libxcb-shm0
    libxcb-sync1 libxcb-util1 libxcb-xfixes0 libxcb-xkb1 libxkbcommon0 libxkbcommon-x11-0
    libsm6 libice6 libwayland-client0 libwayland-cursor0 libwayland-egl1 libegl1 libgl1
    # printing (Qt's CUPS print support plugin: "Print…" lists the system's printers)
    libcups2
    # sound: libQt6Multimedia links PulseAudio's client library (audio out and in on Linux; Qt's
    # FFmpeg backend plays through it, PipeWire's pulse server included); the FFmpeg backend's
    # plugin links X11's RandR and Ext and libdrm (and FFmpeg bzip2 and zlib) — without them Qt
    # finds no backend ("No QtMultimedia backends found") and nothing plays
    libpulse0 libxrandr2 libxext6 libdrm2 libbz2-1.0 zlib1g
    # spell checking: Hunspell (bundled by linuxdeploy; CMake finds it through pkg-config, which
    # minimal containers lack) and the dictionaries copied into the AppDir
    pkg-config libhunspell-dev hunspell-pl hunspell-en-us
  )
  # The C++ standard library Clang compiles against (and the app needs at run time) is GCC's:
  # Ubuntu 22.04's default g++ 11 lacks parts of C++20; g++-12 is in its main archive.
  local default_gcc
  default_gcc=$(apt-cache show --no-all-versions gcc 2>/dev/null | sed -nE 's/^Version: ([0-9]+:)?([0-9]+).*/\2/p' | head -n 1)
  if ((${default_gcc:-0} < 12)) && installable g++-12; then
    packages+=(g++-12)
  fi
  # The compiler: Clang 18, as every other build uses Clang (docs/PERFORMANCE.md "GCC or Clang": a
  # smaller app at the same speed) — the distribution's (Ubuntu 24.04), else LLVM's own apt
  # repository (Ubuntu 22.04 has Clang 14 at most).
  local llvm_repo=0
  # (Its lld too: the order of the functions a start runs, cmake/startup-order.txt, and identical
  # code folded — what the linker gives the Nix package — need lld; GNU ld takes neither.)
  if installable clang-18; then
    packages+=(clang-18)
    installable lld-18 && packages+=(lld-18)
  else
    llvm_repo=1
  fi
  "${sudo[@]}" apt-get install -y -q --no-install-recommends "${packages[@]}"
  if ((llvm_repo)); then
    local codename
    codename=$(sed -nE 's/^VERSION_CODENAME=//p' /etc/os-release)
    [[ -n $codename ]] || die "no VERSION_CODENAME in /etc/os-release (LLVM's repository is per release)"
    "${sudo[@]}" install -d -m 0755 /etc/apt/keyrings
    curl -fsSL https://apt.llvm.org/llvm-snapshot.gpg.key | "${sudo[@]}" tee /etc/apt/keyrings/llvm.asc >/dev/null
    echo "deb [signed-by=/etc/apt/keyrings/llvm.asc] https://apt.llvm.org/$codename/ llvm-toolchain-$codename-18 main" |
      "${sudo[@]}" tee /etc/apt/sources.list.d/llvm-18.list >/dev/null
    "${sudo[@]}" apt-get update -q
    "${sudo[@]}" apt-get install -y -q --no-install-recommends clang-18 lld-18
  fi
  # The Rust half (docs/RUST.md): rustup and the Rust of rust/rust-toolchain.toml, in ~/.cargo.
  "$ROOT/scripts/rust-setup.sh"
}

case ${1:-} in
  -h | --help)
    awk 'NR > 2 && /^#/ { sub(/^# ?/, ""); print; next } NR > 2 { exit }' "$SCRIPT"
    exit 0
    ;;
  --install-deps)
    install_deps
    exit 0
    ;;
  "") ;;
  *) die "unknown argument: $1 (see --help)" ;;
esac

[[ ! -e /etc/NIXOS ]] || die "NixOS: build the AppImage in a container (see --help), or use nix build .#brulion"

# Rust (--install-deps put it in ~/.cargo: scripts/rust-setup.sh).
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
command -v cargo >/dev/null || die "no cargo: run --install-deps (or scripts/rust-setup.sh)"

QT_ROOT=${QT_ROOT:-$HOME/.cache/brulion-qt}
QT_DIR=${QT_DIR:-$QT_ROOT/$QT_VERSION/$qt_subdir}
BUILD_DIR=${BUILD_DIR:-build-appimage}
DIST_DIR=${DIST_DIR:-dist-appimage}
JOBS=${JOBS:-$(nproc)}
LINUXDEPLOY_DIR=${LINUXDEPLOY_DIR:-$HOME/.cache/brulion-linuxdeploy}
TOOLS_VENV=${XDG_CACHE_HOME:-$HOME/.cache}/brulion-appimage-venv
VERSION=$(sed -nE 's/^[[:space:]]*VERSION[[:space:]]+([0-9]+\.[0-9]+\.[0-9]+).*/\1/p' CMakeLists.txt | head -n 1)
[[ -n $VERSION ]] || die "cannot read the project version from CMakeLists.txt"
APPDIR=$BUILD_DIR/AppDir
APP_ID=io.github.januszbit.brulion

info "Brulion $VERSION AppImage ($ARCH), Qt $QT_VERSION"

# --- Python tools (aqtinstall; CMake when the system one is too old) ---------------------------

tools_venv() {
  if [[ ! -x $TOOLS_VENV/bin/pip ]]; then
    python3 -m venv "$TOOLS_VENV" || die "python3 -m venv failed (install python3-venv, or run --install-deps)"
    "$TOOLS_VENV/bin/pip" install --quiet --upgrade pip
  fi
}

aqt() {
  if command -v uvx >/dev/null; then
    uvx --from "aqtinstall==$AQT_VERSION" aqt "$@"
  elif command -v pipx >/dev/null; then
    pipx run --spec "aqtinstall==$AQT_VERSION" aqt "$@"
  else
    tools_venv
    [[ -x $TOOLS_VENV/bin/aqt ]] || "$TOOLS_VENV/bin/pip" install --quiet "aqtinstall==$AQT_VERSION"
    # aqtinstall tries each archive as ZIP before 7z, and before Python 3.14 zipfile.is_zipfile()
    # takes some .7z files for ZIP (Qt 6.11.2's linux_arm64 qttools: "Bad offset for central
    # directory", on every mirror). A .pth line, run by every interpreter of the venv (also aqt's
    # spawned workers), keeps .7z files out of ZIP detection.
    local site
    site=$("$TOOLS_VENV/bin/python" -c 'import sysconfig; print(sysconfig.get_paths()["purelib"])')
    printf '%s\n' "import zipfile; _is_zip = zipfile.is_zipfile; zipfile.is_zipfile = lambda f: not str(getattr(f, 'name', f)).lower().endswith('.7z') and _is_zip(f)" \
      >"$site/brulion-7z-not-zip.pth"
    "$TOOLS_VENV/bin/aqt" "$@"
  fi
}

cmake_ok() {
  command -v cmake >/dev/null && command -v ninja >/dev/null || return 1
  local have
  have=$(cmake --version | sed -nE '1s/^cmake version ([0-9]+\.[0-9]+).*/\1/p')
  printf '%s\n%s\n' "$CMAKE_MIN" "$have" | sort -C -V
}
if [[ -x $TOOLS_VENV/bin/cmake ]]; then export PATH="$TOOLS_VENV/bin:$PATH"; fi
if ! cmake_ok; then
  info "Installing CMake >= $CMAKE_MIN and Ninja into $TOOLS_VENV"
  tools_venv
  "$TOOLS_VENV/bin/pip" install --quiet "cmake>=$CMAKE_MIN,<5" ninja
  export PATH="$TOOLS_VENV/bin:$PATH"
  cmake_ok || die "no usable cmake >= $CMAKE_MIN and ninja"
fi

# Clang (--install-deps: clang-18), the newest one there is; else g++ 12+ (C++20; Ubuntu 22.04
# defaults to 11). CC / CXX set by the caller win.
if [[ -z ${CXX:-} ]]; then
  for v in 21 20 19 18; do
    if command -v "clang++-$v" >/dev/null; then
      export CC=clang-$v CXX=clang++-$v
      break
    fi
  done
fi
if [[ -z ${CXX:-} ]]; then
  for v in 14 13 12; do
    if command -v "g++-$v" >/dev/null; then
      export CC=gcc-$v CXX=g++-$v
      break
    fi
  done
fi
# Clang compiles against GCC's libstdc++, but on its own it may take an older GCC than the newest
# one there is (Ubuntu 22.04: GCC 11, whose libstdc++ lacks parts of C++20): name the newest GCC
# with C++ headers, 12 at least. Its libstdc++.so is the system's own (Ubuntu 22.04's is GCC 12's).
if [[ ${CXX:-} == *clang* ]]; then
  gcc_dir=
  for dir in /usr/lib/gcc/"$ARCH"-linux-gnu/*/; do
    dir=${dir%/}
    v=${dir##*/}
    [[ $v =~ ^[0-9]+$ && -f $dir/crtbegin.o && -d /usr/include/c++/$v ]] || continue
    [[ -n $gcc_dir && ${v} -le ${gcc_dir##*/} ]] || gcc_dir=$dir
  done
  [[ -n $gcc_dir && ${gcc_dir##*/} -ge 12 ]] ||
    die "$CXX needs the C++ library of GCC 12 or newer (g++-12; --install-deps installs it)"
  gcc_flags="--gcc-install-dir=$gcc_dir"
  # libstdc++ before GCC 13 calls the deprecated std::get_temporary_buffer in std::stable_sort and
  # its kin without silencing it, and Clang reports that use in the system header: a warning
  # there, not an error (every other build still fails on our own deprecated calls).
  ((${gcc_dir##*/} >= 13)) || gcc_flags+=" -Wno-error=deprecated-declarations"
  export CFLAGS="$gcc_flags ${CFLAGS:-}" CXXFLAGS="$gcc_flags ${CXXFLAGS:-}"
  echo "$CXX over $gcc_dir"
fi
echo "CMake $(cmake --version | head -n 1 | cut -d' ' -f3), Ninja $(ninja --version), ${CXX:-c++} $("${CXX:-c++}" -dumpversion)"

# --- Qt -----------------------------------------------------------------------------------------

# Qt PDF (`qtpdf`, an extension of Qt's repository: about 4.5 MB) draws the PDF pages of drawings'
# backdrops (src/platform/pdfpages_qtpdf.cpp); Qt Multimedia (`qtmultimedia`, with Qt's own FFmpeg)
# plays audio and video in notes and records voice notes (src/app/media); Qt Shader Tools
# (`qtshadertools`: qsb) compiles the shaders of Atrament's GPU renderer (docs/ATRAMENT.md). A Qt
# installed before without them gets them now.
if [[ ! -f $QT_DIR/lib/cmake/Qt6/Qt6Config.cmake || ! -f $QT_DIR/lib/cmake/Qt6Pdf/Qt6PdfConfig.cmake
  || ! -f $QT_DIR/lib/cmake/Qt6Multimedia/Qt6MultimediaConfig.cmake
  || ! -f $QT_DIR/lib/cmake/Qt6ShaderTools/Qt6ShaderToolsConfig.cmake ]]; then
  [[ $QT_DIR == "$QT_ROOT/$QT_VERSION/$qt_subdir" ]] || die "QT_DIR=$QT_DIR has no lib/cmake/Qt6 with Qt6Pdf, Qt6Multimedia and Qt6ShaderTools"
  info "Installing Qt $QT_VERSION $aqt_arch with qtpdf, qtmultimedia and qtshadertools (aqt $AQT_VERSION) into $QT_ROOT"
  mkdir -p "$QT_ROOT"
  # Qt mirrors occasionally serve a truncated archive ("Bad offset for central directory"):
  # retry a few times before giving up.
  # Later attempts go to other official mirrors (a bad mirror keeps serving the same file).
  mirrors=("" "https://ftp.fau.de/qtproject/" "https://mirrors.ocf.berkeley.edu/qt/")
  for attempt in 1 2 3; do
    base=()
    [[ -n ${mirrors[attempt - 1]} ]] && base=(--base "${mirrors[attempt - 1]}")
    aqt install-qt "$aqt_host" desktop "$QT_VERSION" "$aqt_arch" -O "$QT_ROOT" -m qtpdf qtmultimedia qtshadertools "${base[@]}" && break
    ((attempt < 3)) || die "aqt failed to install Qt $QT_VERSION $aqt_arch"
    info "aqt failed (attempt $attempt), retrying with another mirror in 20 s"
    sleep 20
  done
fi
[[ -x $QT_DIR/bin/qmake ]] || die "$QT_DIR/bin/qmake missing"
echo "Qt: $QT_DIR"

# --- linuxdeploy ---------------------------------------------------------------------------------

fetch_tool() { # <repository> <tag> <file>
  local file=$LINUXDEPLOY_DIR/$3 expected=${SHA256[$3]}
  if [[ ! -x $file ]] || ! sha256sum --check --status <<<"$expected  $file"; then
    info "Downloading $3 ($2)"
    mkdir -p "$LINUXDEPLOY_DIR"
    curl -fsSL --retry 3 -o "$file.part" "https://github.com/$1/releases/download/$2/$3"
    if ! sha256sum --check --status <<<"$expected  $file.part"; then
      rm -f -- "$file.part"
      die "$3: SHA-256 mismatch (expected $expected)"
    fi
    chmod +x "$file.part"
    mv -f -- "$file.part" "$file"
  fi
}
fetch_tool linuxdeploy/linuxdeploy "$LINUXDEPLOY_TAG" "linuxdeploy-$ARCH.AppImage"
fetch_tool linuxdeploy/linuxdeploy-plugin-qt "$LINUXDEPLOY_QT_TAG" "linuxdeploy-plugin-qt-$ARCH.AppImage"
# Containers and CI runners have no FUSE: the AppImages extract themselves instead.
export APPIMAGE_EXTRACT_AND_RUN=1

# Hosts that register AppImages with binfmt_misc (e.g. NixOS with programs.appimage.binfmt)
# hand every AppImage to their interpreter, which does not exist inside a container: running
# one fails with "No such file or directory". Copies with the AppImage magic bytes zeroed
# ("AI\x02" at offset 8, unused by the runtime) run as the plain ELF executables they are.
runnable_copy() { # <appimage> <copy>
  cp -f -- "$1" "$2"
  printf '\0\0\0' | dd of="$2" bs=1 seek=8 count=3 conv=notrunc status=none
  chmod +x "$2"
}
TOOLS_DIR=$LINUXDEPLOY_DIR/runnable
mkdir -p "$TOOLS_DIR"
for tool in "linuxdeploy-$ARCH.AppImage" "linuxdeploy-plugin-qt-$ARCH.AppImage"; do
  runnable_copy "$LINUXDEPLOY_DIR/$tool" "$TOOLS_DIR/$tool"
done

# --- llama.cpp and whisper.cpp ------------------------------------------------------------------

# The model on the device, search by meaning and transcripts (cmake/BrulionLocalAi.cmake,
# cmake/BrulionSpeech.cmake): their pinned sources, required (ON) so that a missing piece fails
# the build instead of leaving it out.
LOCAL_AI=on
case ${BRULION_LOCAL_AI:-auto} in
  OFF | off | 0 | false) LOCAL_AI=off ;;
esac
local_ai_args=()
if [[ $LOCAL_AI == on ]]; then
  if [[ -z ${BRULION_LLAMA_SOURCE_DIR:-} ]]; then
    info "llama.cpp for the model on the device (scripts/llama-source.sh)"
    BRULION_LLAMA_SOURCE_DIR=$("$ROOT/scripts/llama-source.sh") || die "no llama.cpp sources (BRULION_LOCAL_AI=OFF builds without)"
  fi
  [[ -f $BRULION_LLAMA_SOURCE_DIR/include/llama.h ]] || die "BRULION_LLAMA_SOURCE_DIR=$BRULION_LLAMA_SOURCE_DIR has no include/llama.h"
  if [[ -z ${BRULION_WHISPER_SOURCE_DIR:-} ]]; then
    BRULION_WHISPER_SOURCE_DIR=$("$ROOT/scripts/llama-source.sh" --whisper) || die "no whisper.cpp sources"
  fi
  [[ -f $BRULION_WHISPER_SOURCE_DIR/include/whisper.h ]] || die "BRULION_WHISPER_SOURCE_DIR=$BRULION_WHISPER_SOURCE_DIR has no include/whisper.h"
  echo "llama.cpp: $BRULION_LLAMA_SOURCE_DIR"
  echo "whisper.cpp: $BRULION_WHISPER_SOURCE_DIR"
  local_ai_args=(-DBRULION_LOCAL_AI=ON -DBRULION_LLAMA_SOURCE_DIR="$BRULION_LLAMA_SOURCE_DIR"
    -DBRULION_SPEECH=ON -DBRULION_WHISPER_SOURCE_DIR="$BRULION_WHISPER_SOURCE_DIR")
else
  local_ai_args=(-DBRULION_LOCAL_AI=OFF)
fi
# lld where Clang has its own (cmake/BrulionSize.cmake: the start-up order, --icf=safe), with a
# CMake that can be told (CMAKE_LINKER_TYPE, 3.29); else the system's linker as before.
linker_args=()
if [[ ${CXX:-} =~ clang\+\+-([0-9]+)$ ]] && command -v "ld.lld-${BASH_REMATCH[1]}" >/dev/null; then
  cmake_version=$(cmake --version | sed -nE '1s/^cmake version ([0-9]+)\.([0-9]+).*/\1 \2/p')
  read -r cmake_major cmake_minor <<<"$cmake_version"
  if ((cmake_major > 3 || (cmake_major == 3 && cmake_minor >= 29))); then
    linker_args=(-DCMAKE_LINKER_TYPE=LLD)
    echo "linker: lld (ld.lld-${BASH_REMATCH[1]})"
  fi
fi
launcher_args=()
if command -v ccache >/dev/null; then
  launcher_args=(-DCMAKE_C_COMPILER_LAUNCHER=ccache -DCMAKE_CXX_COMPILER_LAUNCHER=ccache)
  echo "ccache: $(ccache --version | head -n 1) (${CCACHE_DIR:-default folder})"
fi

# --- build + test --------------------------------------------------------------------------------

info "Configuring ($BUILD_DIR)"
# CMAKE_INSTALL_LIBDIR=lib: usr/lib as linuxdeploy bundles into it, not Debian's multiarch
# usr/lib/<arch>-linux-gnu — the model runner's folder is usr/lib/brulion, Qt one up.
cmake -S "$ROOT" -B "$BUILD_DIR" -G Ninja \
  -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_PREFIX_PATH="$QT_DIR" \
  -DCMAKE_INSTALL_PREFIX=/usr \
  -DCMAKE_INSTALL_LIBDIR=lib \
  -DBUILD_TESTING="$([[ ${BRULION_APPIMAGE_TESTS:-1} == 1 ]] && echo ON || echo OFF)" \
  -DBRULION_WERROR="${BRULION_WERROR:-ON}" \
  -DBRULION_SPELL_BACKEND=hunspell \
  "${local_ai_args[@]}" "${launcher_args[@]}" "${linker_args[@]}"

info "Building (-j$JOBS)"
cmake --build "$BUILD_DIR" --parallel "$JOBS"
if command -v ccache >/dev/null; then ccache --show-stats | head -n 12 || true; fi

if [[ ${BRULION_APPIMAGE_TESTS:-1} == 1 ]]; then
  info "Unit tests"
  QT_QPA_PLATFORM=offscreen ctest --test-dir "$BUILD_DIR" --output-on-failure --parallel "$JOBS"
fi

# --- AppDir ------------------------------------------------------------------------------------

info "Installing into $APPDIR"
rm -rf -- "$APPDIR"
# --strip: the programs and libraries without their symbol tables (a third of the app's file: the
# long names of the C++ that qmlcachegen writes; docs/PERFORMANCE.md "Build times"). A crash report
# names functions from the dynamic symbols, which stay (src/platform/crashreport.h).
DESTDIR=$(cd -- "$BUILD_DIR" && pwd)/AppDir cmake --install "$BUILD_DIR" --strip
[[ -x $APPDIR/usr/bin/brulion ]] || die "cmake --install did not install usr/bin/brulion"
# The command line is reached through the app's binary (`Brulion.AppImage cli …`, docs/CLI.md):
# the AppImage has one entry point, so the separate brulion-cli stays out.
rm -f -- "$APPDIR/usr/bin/brulion-cli"
# The model on the device (src/app/CMakeLists.txt): its plugin, search by meaning's and speech
# recognition's, llama.cpp's libraries and processor plugins, all in usr/lib/brulion.
if [[ $LOCAL_AI == on ]]; then
  [[ -f $APPDIR/usr/lib/brulion/libbrulion_localai.so ]] ||
    die "cmake --install did not install usr/lib/brulion/libbrulion_localai.so (the model on the device)"
fi
# Spell checking's dictionaries (hunspell-pl, hunspell-en-us; their licences next to them): the app
# looks in <usr/bin>/../share/hunspell (src/platform/spelldictionaries.h).
SPELL_DICTS=${SPELL_DICTS:-/usr/share/hunspell}
mkdir -p "$APPDIR/usr/share/hunspell"
for dict in pl_PL en_US; do
  for ext in aff dic; do
    [[ -f $SPELL_DICTS/$dict.$ext ]] || die "$SPELL_DICTS/$dict.$ext missing (install hunspell-pl and hunspell-en-us: --install-deps)"
    cp -L -- "$SPELL_DICTS/$dict.$ext" "$APPDIR/usr/share/hunspell/"
  done
done
for doc in hunspell-pl:pl_PL hunspell-en-us:en_US; do
  copyright=/usr/share/doc/${doc%%:*}/copyright
  if [[ -f $copyright ]]; then cp -- "$copyright" "$APPDIR/usr/share/hunspell/${doc##*:}.copyright"; fi
done

# Desktop entry and icon: the installed ones when the build provides them, else generated here.
desktop=$(find "$APPDIR/usr/share/applications" -name '*.desktop' -print -quit 2>/dev/null || true)
if [[ -z $desktop ]]; then
  desktop=$BUILD_DIR/$APP_ID.desktop
  cat >"$desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Brulion
GenericName=Markdown notes
GenericName[pl]=Notatki w Markdown
Comment=Offline-first Markdown notes: outliner, journals, calendar, reminders, calculations
Comment[pl]=Notatki w Markdown offline: konspekty, dziennik, kalendarz, przypomnienia, obliczenia
Exec=brulion --open %U
Icon=io.github.januszbit.brulion
Terminal=false
Categories=Office;Utility;
MimeType=x-scheme-handler/brulion;
StartupNotify=true
Keywords=notes;markdown;outliner;journal;calendar;reminders;notatki;dziennik;kalendarz;przypomnienia;
StartupWMClass=brulion
EOF
fi
icon=$(find "$APPDIR/usr/share/icons" \( -name "$APP_ID.svg" -o -name "$APP_ID.png" \) -print -quit 2>/dev/null || true)
if [[ -z $icon ]]; then
  icon=$BUILD_DIR/$APP_ID.svg
  cp -- assets/logo.svg "$icon"
fi

# --- linuxdeploy ---------------------------------------------------------------------------------

mkdir -p "$DIST_DIR"
appimage=$DIST_DIR/Brulion-$VERSION-$ARCH.AppImage
# appimagetool runs zsyncmake in the current directory ($ROOT): it writes <name>.zsync here.
zsync=$(basename -- "$appimage").zsync
rm -f -- "$appimage" "$appimage.zsync" "$zsync"

info "Bundling Qt and packing $appimage"
# Qt Multimedia's GStreamer backend (in Qt's aarch64 packages, not in the x86_64 ones) is set aside
# while linuxdeploy deploys Qt and put back afterwards: linuxdeploy-plugin-qt deploys every plugin of
# plugins/multimedia, and this one links GStreamer's libraries (gst-plugins-bad's libgstplay too),
# which the build container lacks ("Could not find dependency: libgstpbutils-1.0.so.0") and an
# AppImage cannot count on; the FFmpeg backend plays and records everything (it is removed below
# all the same, for a Qt whose folder cannot be changed).
gst_plugin=$QT_DIR/plugins/multimedia/libgstreamermediaplugin.so
gst_aside=$BUILD_DIR/qt-gstreamer-plugin-aside
restore_gst_plugin() {
  if [[ -f $gst_aside/libgstreamermediaplugin.so ]]; then
    mv -f -- "$gst_aside/libgstreamermediaplugin.so" "$gst_plugin"
  fi
}
if [[ -f $gst_plugin ]]; then
  mkdir -p -- "$gst_aside"
  if mv -- "$gst_plugin" "$gst_aside/"; then
    trap restore_gst_plugin EXIT
  else
    printf 'warning: cannot set %s aside: linuxdeploy needs GStreamer'"'"'s libraries to deploy it\n' "$gst_plugin" >&2
  fi
fi
(
  export QMAKE=$QT_DIR/bin/qmake
  export LD_LIBRARY_PATH=$QT_DIR/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}
  # QML modules imported by our QML (compiled into the binary, so qmlimportscanner reads the sources).
  export QML_SOURCES_PATHS=$ROOT/src/app/qml
  # Wayland next to the default xcb: the platform plugin, and (through the module name) the
  # shell/decoration/graphics integration plugins. offscreen: headless runs and the check below.
  export EXTRA_PLATFORM_PLUGINS="libqwayland.so;libqoffscreen.so"
  export EXTRA_QT_MODULES="waylandcompositor"
  export LDAI_OUTPUT=$appimage LINUXDEPLOY_OUTPUT_VERSION=$VERSION LDAI_NO_APPSTREAM=1
  # usr/lib/brulion as cmake --install left it: linuxdeploy deploys the dependencies of every
  # library under usr/lib, and would copy llama.cpp's libraries (the plugins' dependencies, found
  # next to them) into usr/lib — a second copy nothing loads. Its run paths stay ($ORIGIN kept).
  export LINUXDEPLOY_EXCLUDED_LIBRARIES='libllama.so*;libmtmd.so*;libggml*.so*'
  # The plugin finds linuxdeploy-plugin-qt next to linuxdeploy or on PATH.
  export PATH="$TOOLS_DIR:$PATH"
  "$TOOLS_DIR/linuxdeploy-$ARCH.AppImage" --appdir "$APPDIR" \
    --executable "$APPDIR/usr/bin/brulion" --desktop-file "$desktop" --icon-file "$icon" \
    --plugin qt
  # linuxdeploy-plugin-qt copies the folder of every QML import whole, so `import QtQuick` brings
  # all of qml/QtQuick: every Qt Quick Controls style and QtQuick.Dialogs, which Brulion never
  # loads (QtQuick.Controls.Basic, FilePicker; docs/PERFORMANCE.md L9). Out before packing; the
  # second run only packs (and deploys what the remaining files need). Native too: the style that
  # stands for the platform's own, whose library links Fusion's in Qt 6.12 (x86_64), so with it
  # left the second run brought Fusion back.
  for style in Material Universal Imagine Fusion FluentWinUI3 Native; do
    rm -rf -- "$APPDIR/usr/qml/QtQuick/Controls/$style"
    rm -f -- "$APPDIR/usr/lib/libQt6QuickControls2$style"*.so*
  done
  rm -rf -- "$APPDIR/usr/qml/QtQuick/Dialogs"
  rm -f -- "$APPDIR/usr/lib/libQt6QuickDialogs2"*.so*
  # The same for Qt PDF's QML module (QtQuick.Pdf) and its picture plugin: Brulion draws PDF pages
  # with libQt6Pdf itself (src/platform/pdfpages_qtpdf.cpp), never through QML or QImageReader.
  rm -rf -- "$APPDIR/usr/qml/QtQuick/Pdf"
  rm -f -- "$APPDIR/usr/lib/libQt6PdfQuick"*.so* "$APPDIR/usr/plugins/imageformats/libqpdf.so"
  # Qt Multimedia's GStreamer backend (it needs the system's GStreamer, which an AppImage cannot
  # count on) and spatial audio (Qt Quick 3D): the FFmpeg backend plays and records everything.
  rm -f -- "$APPDIR/usr/plugins/multimedia/libgstreamermediaplugin.so"
  rm -rf -- "$APPDIR/usr/qml/QtQuick3D"
  rm -f -- "$APPDIR/usr/lib/libQt6SpatialAudio"*.so* "$APPDIR/usr/lib/libQt6Quick3DSpatialAudio"*.so*
  # linuxdeploy-plugin-qt's AppRun hook exports QT_QPA_PLATFORMTHEME=gtk2 on GNOME and XFCE, over
  # the user's own value: a Qt 5 theme Qt 6 does not have, and with the variable set main.cpp
  # does not choose the XDG portal, so the file pickers were Qt's widget dialog there. Out; AppRun
  # becomes the program again (linuxdeploy's wrapper sources the hook; with other hooks left the
  # second run writes a wrapper for them).
  rm -f -- "$APPDIR/apprun-hooks/linuxdeploy-plugin-qt-hook.sh"
  if [[ -d $APPDIR/apprun-hooks && -z $(ls -A -- "$APPDIR/apprun-hooks") ]]; then
    rmdir -- "$APPDIR/apprun-hooks"
    if [[ -e $APPDIR/AppRun.wrapped || -L $APPDIR/AppRun.wrapped ]]; then
      rm -f -- "$APPDIR/AppRun"
      mv -- "$APPDIR/AppRun.wrapped" "$APPDIR/AppRun"
    fi
  fi
  "$TOOLS_DIR/linuxdeploy-$ARCH.AppImage" --appdir "$APPDIR" --output appimage
)
restore_gst_plugin
trap - EXIT
[[ -f $appimage ]] || die "linuxdeploy produced no $appimage"
chmod +x "$appimage"
# The update file belongs next to the AppImage: the release publishes the two together, and the
# .zsync refers to the AppImage by its file name.
if [[ -n ${LDAI_UPDATE_INFORMATION:-} ]]; then
  [[ -f $zsync ]] || die "no $zsync although LDAI_UPDATE_INFORMATION is set (is zsyncmake installed? --install-deps)"
  [[ $zsync -ef $appimage.zsync ]] || mv -f -- "$zsync" "$appimage.zsync"
fi

# --- check ---------------------------------------------------------------------------------------

info "Checking $appimage"
check_dir=$BUILD_DIR/appimage-check
rm -rf -- "$check_dir"
mkdir -p "$check_dir"
runnable_copy "$appimage" "$check_dir/brulion.AppImage"
(cd "$check_dir" && ./brulion.AppImage --appimage-extract >/dev/null)
missing=$(find "$check_dir/squashfs-root/usr" -type f \( -name '*.so*' -o -path '*/bin/brulion' \) -print0 |
  xargs -0 ldd 2>/dev/null | grep 'not found' | sort -u || true)
[[ -z $missing ]] || die "unresolved libraries in the AppImage:"$'\n'"$missing"
# The model on the device, search by meaning and speech recognition (src/app/CMakeLists.txt): the
# three plugins, llama.cpp's libraries and this architecture's processor plugins
# (3rdparty/llama/CMakeLists.txt) in usr/lib/brulion, none of them a second time in usr/lib.
if [[ $LOCAL_AI == on ]]; then
  brulion_lib=$check_dir/squashfs-root/usr/lib/brulion
  case $ARCH in
    x86_64) cpus=(zen4 skylakex alderlake haswell) ;;
    aarch64) cpus=(armv8.6_1 armv8.2_2 armv8.2_1 armv8.0_1) ;;
  esac
  for lib in libbrulion_localai.so libbrulion_semantic.so libbrulion_speech.so libllama.so libmtmd.so libggml.so \
    libggml-base.so "${cpus[@]/#/libggml-cpu-}"; do
    [[ $lib == libggml-cpu-* ]] && lib+=.so
    compgen -G "$brulion_lib/$lib*" >/dev/null || die "usr/lib/brulion/$lib missing from the AppImage (the model on the device)"
  done
  twice=$(find "$check_dir/squashfs-root/usr/lib" -maxdepth 1 \( -name 'libllama.so*' -o -name 'libmtmd.so*' \
    -o -name 'libggml*.so*' -o -name 'libbrulion_*.so*' \) -printf '%f\n')
  [[ -z $twice ]] || die "llama.cpp's libraries also in usr/lib (linuxdeploy copied them out of usr/lib/brulion): $twice"
  printf 'the model on the device: usr/lib/brulion %s (%s)\n' "$(du -sh "$brulion_lib" | cut -f1)" \
    "$(cd "$brulion_lib" && echo *.so*)"
fi
# platformthemes/libqxdgdesktopportal.so: the desktop's own file pickers through xdg-desktop-portal
# (main.cpp selects it inside the AppImage; FilePicker, docs/UI.md "File pickers").
# multimedia/libffmpegmediaplugin.so: Qt Multimedia's FFmpeg backend (audio and video in notes,
# voice notes; the GStreamer one is left out above).
for plugin in platforms/libqxcb.so platforms/libqwayland.so platforms/libqoffscreen.so \
  platformthemes/libqxdgdesktopportal.so multimedia/libffmpegmediaplugin.so; do
  [[ -f $check_dir/squashfs-root/usr/plugins/$plugin ]] || die "plugin $plugin missing from the AppImage"
done
# Only the Basic style, no QtQuick.Dialogs (pruned above; docs/PERFORMANCE.md L9), no QtQuick.Pdf;
# libQt6Pdf itself is there (the PDF pages of drawings' backdrops).
unused_qml=""
for path in qml/QtQuick/Dialogs qml/QtQuick/Pdf qml/QtQuick/Controls/{Material,Universal,Imagine,Fusion,FluentWinUI3,Native} \
  plugins/imageformats/libqpdf.so; do
  [[ ! -e $check_dir/squashfs-root/usr/$path ]] || unused_qml+=" $path"
done
for lib in "$check_dir"/squashfs-root/usr/lib/libQt6QuickDialogs2* "$check_dir"/squashfs-root/usr/lib/libQt6PdfQuick* \
  "$check_dir"/squashfs-root/usr/lib/libQt6QuickControls2{Material,Universal,Imagine,Fusion,FluentWinUI3,Native}*; do
  [[ ! -e $lib ]] || unused_qml+=" ${lib##*/}"
done
[[ -z $unused_qml ]] || die "unused Qt Quick styles, QtQuick.Dialogs or QtQuick.Pdf in the AppImage: $unused_qml"
[[ -n $(find "$check_dir/squashfs-root/usr/lib" -maxdepth 1 -name 'libQt6Pdf.so*' -print -quit) ]] ||
  die "libQt6Pdf missing from the AppImage (the PDF pages of drawings' backdrops)"
# Spell checking: Hunspell and the Polish and English dictionaries.
[[ -n $(find "$check_dir/squashfs-root/usr/lib" -maxdepth 1 -name 'libhunspell*.so*' -print -quit) ]] ||
  die "libhunspell missing from the AppImage (spell checking)"
for f in pl_PL.aff pl_PL.dic en_US.aff en_US.dic; do
  [[ -s $check_dir/squashfs-root/usr/share/hunspell/$f ]] || die "usr/share/hunspell/$f missing from the AppImage (spell checking)"
done
# "Open with → Other application → Brulion" and brulion:// links: the desktop entry AppImage
# integration tools (Gear Lever, AppImageLauncher, appimaged) install keeps --open %U, declares no
# file types (a desktop without a default program would make Brulion the default for every text
# file: docs/NIXOS.md) but the brulion:// scheme (docs/UI.md "Automation"), and has StartupNotify
# (the launcher's activation token: the running Brulion comes to the front).
entry=$(find "$check_dir/squashfs-root" -maxdepth 1 -name '*.desktop' -print -quit)
[[ -n $entry ]] || die "no desktop entry at the top of the AppImage"
grep -q -- '^Exec=.* --open %U$' "$entry" || die "the AppImage's desktop entry does not open files and links (Exec … --open %U)"
grep -qx 'MimeType=x-scheme-handler/brulion;' "$entry" || die "the AppImage's desktop entry does not take brulion:// links"
[[ $(grep -c '^MimeType=' "$entry") == 1 ]] || die "the AppImage's desktop entry declares file types (it would become the default program on desktops without one)"
grep -qx 'StartupNotify=true' "$entry" || die "the AppImage's desktop entry has no StartupNotify=true"
(cd "$check_dir/squashfs-root/usr/plugins" && printf 'plugins: %s\n' "$(echo *)")
# Start it headless: it must still be running after 10 s, without QML or plugin errors — and
# without loading any of the model runner's libraries (the dynamic loader's own log, LD_DEBUG):
# they wait for the first question to a model, a search by meaning or a transcript.
set +e
log=$(cd "$check_dir" && LD_DEBUG=files LD_DEBUG_OUTPUT=$PWD/ld-debug QT_QPA_PLATFORM=offscreen HOME=$PWD \
  timeout 10 ./squashfs-root/AppRun 2>&1)
status=$?
set -e
printf '%s\n' "$log" | head -n 40
((status == 124)) || die "Brulion exited with status $status within 10 s"
if grep -E -i 'is not installed|module .* not found|cannot load library|could not load the qt platform plugin|failed to load' <<<"$log"; then
  die "Qt or QML errors at startup"
fi
compgen -G "$check_dir/ld-debug.*" >/dev/null || die "LD_DEBUG wrote nothing: cannot tell what the start loaded"
at_start=$(cat "$check_dir"/ld-debug.* | grep -oE 'file=[^ ]*(libbrulion_(localai|semantic|speech)|libllama|libmtmd|libggml)[^ ]*' |
  sort -u || true)
[[ -z $at_start ]] || die "the app's start loaded the model runner's libraries (they are for its first use):"$'\n'"$at_start"
# … and each of them loads from the AppImage when asked: the plugins, llama.cpp's libraries, a
# processor plugin this runner's processor runs (`brulion cli version --plugins`, docs/CLI.md).
if [[ $LOCAL_AI == on ]]; then
  mkdir -p "$check_dir/home-cli"
  set +e
  plugins=$(cd "$check_dir" && HOME=$PWD/home-cli timeout 120 ./squashfs-root/AppRun cli --compact version --plugins 2>&1)
  status=$?
  set -e
  printf 'version --plugins: %s\n' "$plugins"
  ((status == 0)) || die "the plugins over llama.cpp do not load from the AppImage (brulion cli version --plugins: status $status)"
  for name in model semantic speech; do
    grep -qF "\"$name\":{\"found\":true,\"loaded\":true}" <<<"$plugins" ||
      die "the plugin \"$name\" was not found or not loaded from the AppImage (brulion cli version --plugins)"
  done
fi
# The file pickers on GNOME: no AppRun hook may choose the platform theme, and Qt's first try is
# the XDG portal (main.cpp; APPIMAGE as the AppImage runtime sets it).
if [[ -d $check_dir/squashfs-root/apprun-hooks ]] && grep -rl 'QT_QPA_PLATFORMTHEME' "$check_dir/squashfs-root/apprun-hooks"; then
  die "an AppRun hook sets QT_QPA_PLATFORMTHEME (the file pickers would not use the XDG portal)"
fi
mkdir -p "$check_dir/home-gnome"
set +e
theme_log=$(cd "$check_dir" && APPIMAGE=$PWD/brulion.AppImage XDG_CURRENT_DESKTOP=ubuntu:GNOME QT_QPA_PLATFORM=offscreen \
  QT_FORCE_STDERR_LOGGING=1 QT_LOGGING_RULES='qt.qpa.theme.debug=true' HOME=$PWD/home-gnome timeout 5 ./squashfs-root/AppRun 2>&1)
set -e
first_theme=$(grep -m 1 'Attempting to create platform theme' <<<"$theme_log" || true)
printf 'GNOME: %s\n' "${first_theme:-no platform theme tried}"
[[ $first_theme == *'"xdgdesktopportal"'* ]] ||
  die "on GNOME the AppImage does not ask for the XDG portal theme (file pickers): ${first_theme:-no theme tried}"
rm -rf -- "$check_dir"

if [[ -n ${GITHUB_OUTPUT:-} ]]; then
  {
    echo "version=$VERSION"
    echo "appimage=$appimage"
  } >>"$GITHUB_OUTPUT"
fi

info "Done"
(
  cd "$DIST_DIR"
  sha256sum -- "$(basename -- "$appimage")"
  if [[ -f $zsync ]]; then sha256sum -- "$zsync"; fi
)
echo "AppImage: $(cd -- "$(dirname -- "$appimage")" && pwd)/$(basename -- "$appimage") ($(du -h "$appimage" | cut -f1))"

#!/usr/bin/env bash
# Build and package the standalone native Linux GTK4 + Libadwaita Brulion desktop shell.
#
# Bundles:
#   - bin/brulion                          (launcher setting LD_LIBRARY_PATH, BRULION_RUST_FFI_LIB, BRULION_GTK4_CSS_DIR)
#   - bin/brulion-gtk4                     (compiled Meson GTK4 binary)
#   - lib/libbrulion_blood.so              (Blood C11 ABI library)
#   - lib/libbrulion_platform_ffi.so       (audited Rust platform FFI library)
#   - share/brulion-gtk4/{nocny2,papier2}.css
#   - share/applications/io.github.januszbit.brulion.desktop
#   - share/icons/hicolor/scalable/apps/io.github.januszbit.brulion.svg
#
# Outputs:
#   - <out>/brulion-native-<ver>-linux-<arch>.tar.gz
#   - <out>/brulion-native-<ver>-linux-<arch>.deb   (when dpkg-deb is available)
#
# Prebuilt libraries can be reused via BRULION_BLOOD_LIB and BRULION_RUST_FFI_LIB.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
GTK4_DIR="$REPO_ROOT/blood/native-shells/linux-gtk4"
ASSETS_ICON="$REPO_ROOT/assets/logo.svg"

OUT_DIR="$REPO_ROOT/dist-native-linux"
VERSION=""
SKIP_SMOKE=0

usage() {
  cat <<'EOF'
Usage: scripts/native-linux-pack.sh [options]

Options:
  --out <dir>       Output directory for packaged archives (default: dist-native-linux)
  --version <ver>   Override package version (default: parsed from linux-gtk4/meson.build)
  --skip-smoke      Skip ldd and xvfb-run launcher smoke checks
  -h, --help        Show this help message

Environment:
  BRULION_BLOOD_LIB     Path to prebuilt libbrulion_blood.so (skips Blood build)
  BRULION_RUST_FFI_LIB  Path to prebuilt libbrulion_platform_ffi.so (skips Cargo build)
  CARGO_TARGET_DIR      Optional Cargo target directory when building libbrulion_platform_ffi.so
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out)
      [[ $# -ge 2 ]] || { echo "ERROR: --out requires a directory argument" >&2; exit 2; }
      OUT_DIR="$2"
      shift 2
      ;;
    --version)
      [[ $# -ge 2 ]] || { echo "ERROR: --version requires a version string" >&2; exit 2; }
      VERSION="$2"
      shift 2
      ;;
    --skip-smoke)
      SKIP_SMOKE=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "ERROR: unknown argument: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

if [[ -z "$VERSION" ]]; then
  VERSION="$(sed -n "s/^[[:space:]]*version:[[:space:]]*'\([^']*\)'.*/\1/p" "$GTK4_DIR/meson.build" | head -n1)"
fi
if [[ -z "$VERSION" ]]; then
  echo "ERROR: could not determine version from $GTK4_DIR/meson.build" >&2
  exit 1
fi
if [[ ! "$VERSION" =~ ^[0-9A-Za-z._+-]+$ ]]; then
  echo "ERROR: invalid version string: $VERSION" >&2
  exit 1
fi

RAW_ARCH="$(uname -m)"
case "$RAW_ARCH" in
  x86_64|amd64) ARCH="x86_64" ;;
  aarch64|arm64) ARCH="aarch64" ;;
  *) ARCH="$RAW_ARCH" ;;
esac

PKG_NAME="brulion-native-${VERSION}-linux-${ARCH}"
mkdir -p "$OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"

WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/brulion-native-linux-pack.XXXXXX")"
cleanup() {
  rm -rf "$WORK_DIR"
}
trap cleanup EXIT

LIB_BUILD_DIR="$WORK_DIR/libs"
MESON_BUILD_DIR="$WORK_DIR/meson-build"
STAGE_DIR="$WORK_DIR/$PKG_NAME"
mkdir -p "$LIB_BUILD_DIR" "$STAGE_DIR/bin" "$STAGE_DIR/lib" \
  "$STAGE_DIR/share/brulion-gtk4" \
  "$STAGE_DIR/share/applications" \
  "$STAGE_DIR/share/icons/hicolor/scalable/apps"

# 1. Blood C11 ABI library (`libbrulion_blood.so`)
BLOOD_LIB_SRC="${BRULION_BLOOD_LIB:-}"
if [[ -n "$BLOOD_LIB_SRC" ]]; then
  if [[ ! -f "$BLOOD_LIB_SRC" ]]; then
    echo "ERROR: BRULION_BLOOD_LIB does not exist: $BLOOD_LIB_SRC" >&2
    exit 1
  fi
  echo "[pack] Reusing prebuilt libbrulion_blood.so: $BLOOD_LIB_SRC"
  cp "$BLOOD_LIB_SRC" "$LIB_BUILD_DIR/libbrulion_blood.so"
else
  if ! command -v blood >/dev/null 2>&1; then
    echo "ERROR: 'blood' not found in PATH and BRULION_BLOOD_LIB not set" >&2
    exit 1
  fi
  echo "[pack] Building libbrulion_blood.so..."
  (cd "$REPO_ROOT/blood" && blood build brulion_cabi --emit cdylib --opt=2 -o "$LIB_BUILD_DIR/libbrulion_blood.so")
fi

# 2. Audited Rust platform FFI library (`libbrulion_platform_ffi.so`)
RUST_LIB_SRC="${BRULION_RUST_FFI_LIB:-}"
if [[ -n "$RUST_LIB_SRC" ]]; then
  if [[ ! -f "$RUST_LIB_SRC" ]]; then
    echo "ERROR: BRULION_RUST_FFI_LIB does not exist: $RUST_LIB_SRC" >&2
    exit 1
  fi
  echo "[pack] Reusing prebuilt libbrulion_platform_ffi.so: $RUST_LIB_SRC"
  cp "$RUST_LIB_SRC" "$LIB_BUILD_DIR/libbrulion_platform_ffi.so"
else
  if ! command -v cargo >/dev/null 2>&1; then
    echo "ERROR: 'cargo' not found in PATH and BRULION_RUST_FFI_LIB not set" >&2
    exit 1
  fi
  RUST_TARGET_DIR="${CARGO_TARGET_DIR:-$WORK_DIR/cargo-target}"
  echo "[pack] Building libbrulion_platform_ffi.so (release)..."
  (cd "$REPO_ROOT/rust" && cargo build --release --locked -p brulion-platform-ffi --target-dir "$RUST_TARGET_DIR")
  cp "$RUST_TARGET_DIR/release/libbrulion_platform_ffi.so" "$LIB_BUILD_DIR/libbrulion_platform_ffi.so"
fi

# 3. Compile `brulion-gtk4` via Meson
if ! command -v meson >/dev/null 2>&1 || ! command -v ninja >/dev/null 2>&1; then
  echo "ERROR: 'meson' and 'ninja' are required to build brulion-gtk4" >&2
  exit 1
fi
echo "[pack] Building brulion-gtk4 with Meson..."
meson setup "$MESON_BUILD_DIR" "$GTK4_DIR" \
  --buildtype=release \
  -Dbuild_gui=enabled \
  -Dbrulion_blood_libdir="$LIB_BUILD_DIR"
meson compile -C "$MESON_BUILD_DIR" brulion-gtk4

# 4. Stage self-contained portable directory
echo "[pack] Staging portable bundle at $STAGE_DIR..."
install -m 0755 "$MESON_BUILD_DIR/brulion-gtk4" "$STAGE_DIR/bin/brulion-gtk4"
install -m 0755 "$LIB_BUILD_DIR/libbrulion_blood.so" "$STAGE_DIR/lib/libbrulion_blood.so"
install -m 0755 "$LIB_BUILD_DIR/libbrulion_platform_ffi.so" "$STAGE_DIR/lib/libbrulion_platform_ffi.so"
install -m 0644 "$GTK4_DIR/src/nocny2.css" "$STAGE_DIR/share/brulion-gtk4/nocny2.css"
install -m 0644 "$GTK4_DIR/src/papier2.css" "$STAGE_DIR/share/brulion-gtk4/papier2.css"

if [[ ! -f "$ASSETS_ICON" ]]; then
  echo "ERROR: missing app icon: $ASSETS_ICON" >&2
  exit 1
fi
install -m 0644 "$ASSETS_ICON" "$STAGE_DIR/share/icons/hicolor/scalable/apps/io.github.januszbit.brulion.svg"

cat > "$STAGE_DIR/bin/brulion" <<'EOF'
#!/usr/bin/env sh
set -eu
SELF_PATH="$(readlink -f -- "$0" 2>/dev/null || printf '%s\n' "$0")"
SELF_DIR="$(CDPATH= cd -- "$(dirname -- "$SELF_PATH")" && pwd)"
APP_ROOT="$(CDPATH= cd -- "$SELF_DIR/.." && pwd)"
export LD_LIBRARY_PATH="$APP_ROOT/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export BRULION_RUST_FFI_LIB="${BRULION_RUST_FFI_LIB:-$APP_ROOT/lib/libbrulion_platform_ffi.so}"
export BRULION_GTK4_CSS_DIR="${BRULION_GTK4_CSS_DIR:-$APP_ROOT/share/brulion-gtk4}"
exec "$SELF_DIR/brulion-gtk4" "$@"
EOF
chmod 0755 "$STAGE_DIR/bin/brulion"

cat > "$STAGE_DIR/share/applications/io.github.januszbit.brulion.desktop" <<'EOF'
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
StartupWMClass=io.github.januszbit.brulion
Keywords=notes;markdown;outliner;journal;calendar;reminders;tasks;wiki;
Keywords[pl]=notatki;markdown;konspekt;dziennik;kalendarz;przypomnienia;zadania;wiki;
EOF

# 5. Smoke checks (`ldd` + headless Xvfb startup)
if [[ "$SKIP_SMOKE" -eq 0 ]]; then
  echo "[pack] Running ldd checks..."
  for bin in \
    "$STAGE_DIR/bin/brulion-gtk4" \
    "$STAGE_DIR/lib/libbrulion_blood.so" \
    "$STAGE_DIR/lib/libbrulion_platform_ffi.so"; do
    ldd_out="$(LD_LIBRARY_PATH="$STAGE_DIR/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" ldd "$bin")"
    if echo "$ldd_out" | grep -q "not found"; then
      echo "ERROR: missing shared library dependency in $bin:" >&2
      echo "$ldd_out" | grep "not found" >&2
      exit 1
    fi
  done
  echo "[pack] ldd OK: zero missing shared libraries."

  if command -v xvfb-run >/dev/null 2>&1; then
    echo "[pack] Running packaged launcher smoke test under xvfb-run..."
    SMOKE_HOME="$WORK_DIR/smoke-home"
    SMOKE_LOG="$WORK_DIR/smoke.log"
    mkdir -p "$SMOKE_HOME/.config" "$SMOKE_HOME/.local/share"
    set +e
    env \
      HOME="$SMOKE_HOME" \
      XDG_CONFIG_HOME="$SMOKE_HOME/.config" \
      XDG_DATA_HOME="$SMOKE_HOME/.local/share" \
      G_DEBUG=fatal-criticals \
      xvfb-run -a timeout --signal=TERM 4s "$STAGE_DIR/bin/brulion" >"$SMOKE_LOG" 2>&1
    smoke_rc=$?
    set -e
    # timeout(1) exits 124 when the GUI runs cleanly until terminated.
    if [[ "$smoke_rc" -ne 0 && "$smoke_rc" -ne 124 ]]; then
      echo "ERROR: packaged launcher smoke test failed (exit=$smoke_rc):" >&2
      cat "$SMOKE_LOG" >&2
      exit 1
    fi
    if grep -Eqi "error while loading shared libraries|CRITICAL|Segmentation fault|Adwaita-WARNING" "$SMOKE_LOG"; then
      echo "ERROR: packaged launcher emitted fatal/warning diagnostics:" >&2
      cat "$SMOKE_LOG" >&2
      exit 1
    fi
    echo "[pack] Launcher smoke OK (exit=$smoke_rc, zero criticals/warnings)."
  else
    echo "[pack] WARN: xvfb-run not found — skipping GUI launch smoke check." >&2
  fi
fi

# 6. Create portable tarball
TAR_PATH="$OUT_DIR/${PKG_NAME}.tar.gz"
echo "[pack] Creating $TAR_PATH..."
tar -C "$WORK_DIR" -czf "$TAR_PATH" "$PKG_NAME"
echo "[pack] Wrote $TAR_PATH ($(du -h "$TAR_PATH" | cut -f1))"

# 7. Create .deb package when dpkg-deb is available
if command -v dpkg-deb >/dev/null 2>&1; then
  DEB_ARCH="$(dpkg --print-architecture)"
  DEB_ROOT="$WORK_DIR/deb-root"
  DEB_PREFIX="$DEB_ROOT/opt/brulion-native"
  mkdir -p "$DEB_ROOT/DEBIAN" "$DEB_ROOT/usr/bin" "$DEB_PREFIX" \
    "$DEB_ROOT/usr/share/applications" \
    "$DEB_ROOT/usr/share/icons/hicolor/scalable/apps"

  cp -a "$STAGE_DIR/." "$DEB_PREFIX/"
  ln -s /opt/brulion-native/bin/brulion "$DEB_ROOT/usr/bin/brulion"
  install -m 0644 \
    "$STAGE_DIR/share/applications/io.github.januszbit.brulion.desktop" \
    "$DEB_ROOT/usr/share/applications/io.github.januszbit.brulion.desktop"
  install -m 0644 \
    "$STAGE_DIR/share/icons/hicolor/scalable/apps/io.github.januszbit.brulion.svg" \
    "$DEB_ROOT/usr/share/icons/hicolor/scalable/apps/io.github.januszbit.brulion.svg"

  cat > "$DEB_ROOT/DEBIAN/control" <<EOF
Package: brulion-native
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${DEB_ARCH}
Maintainer: janusz-bit <https://github.com/janusz-bit/brulion>
Depends: libc6, libgtk-4-1 (>= 4.12), libadwaita-1-0 (>= 1.4), libgcc-s1
Description: Offline-first Markdown notes (native GTK4 / Blood shell)
 Brulion combines Obsidian-style Markdown files and Logseq-style outliner
 workflows with journals, calendar, tasks, flashcards, habits, and audited
 Rust FFI crypto/sandbox delegation.
EOF
  chmod 0644 "$DEB_ROOT/DEBIAN/control"

  DEB_PATH="$OUT_DIR/${PKG_NAME}.deb"
  echo "[pack] Building $DEB_PATH..."
  dpkg-deb --build --root-owner-group "$DEB_ROOT" "$DEB_PATH"
  echo "[pack] Wrote $DEB_PATH ($(du -h "$DEB_PATH" | cut -f1))"
else
  echo "[pack] INFO: dpkg-deb not available — skipping .deb packaging."
fi

echo "[pack] Done."

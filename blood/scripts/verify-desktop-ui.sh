#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BLOOD_DIR="$ROOT/blood"
OUT_DIR="${1:-$BLOOD_DIR/packages/brulion_desktop_ui/build}"
BIN="$OUT_DIR/brulion-desktop"
CC_WRAPPER_SRC="$BLOOD_DIR/scripts/desktop-ui-cc.sh"
WGPU_PREFIX="${WGPU_NATIVE_PREFIX:-$HOME/.local/wgpu-native}"

export PATH="$HOME/.local/blood:$PATH"
if ! command -v blood >/dev/null 2>&1; then
  echo "error: blood compiler not found on PATH" >&2
  exit 1
fi

chmod +x "$CC_WRAPPER_SRC"
mkdir -p "$OUT_DIR/screenshots"

# On machines where wgpu-native v29 is installed in a user prefix (not /usr/local),
# Blood's external-package header confinement allows headers inside the compiler's
# resolved `<prefix>/include` directory when `BLOOD_CC` lives in `<prefix>/bin/`.
if [[ -f "/usr/local/include/webgpu/webgpu.h" && -f "/usr/local/lib/libwgpu_native.so" ]]; then
  BLOOD_CC_BIN="${BRULION_CLANG:-$(command -v clang-19 || command -v clang-20 || command -v clang)}"
elif [[ -f "$WGPU_PREFIX/include/webgpu/webgpu.h" && -f "$WGPU_PREFIX/lib/libwgpu_native.so" ]]; then
  mkdir -p "$WGPU_PREFIX/bin"
  BLOOD_CC_BIN="$WGPU_PREFIX/bin/brulion-desktop-cc"
  cp "$CC_WRAPPER_SRC" "$BLOOD_CC_BIN"
  chmod +x "$BLOOD_CC_BIN"
else
  BLOOD_CC_BIN="$CC_WRAPPER_SRC"
fi

echo "==> 1. Checking, linting, and running headless pkg/ui tests for brulion_desktop_ui..."
(
  cd "$BLOOD_DIR"
  blood --all-errors check brulion_desktop_ui
  blood lint brulion_desktop_ui
  blood test brulion_desktop_ui --show-output
)

echo "==> 2. Building unified native desktop binary (Blood pkg/ui + brulion_shell + brulion_ui_state)..."
(
  cd "$BLOOD_DIR"
  WGPU_NATIVE_PREFIX="$WGPU_PREFIX" BLOOD_CC="$BLOOD_CC_BIN" blood build brulion_desktop_ui.main --opt=2 -o "$BIN"
)
ls -lh "$BIN"

echo "==> 3. Rendering headless GPU PNG screenshots for EVERY Desktop window & modal..."
export VK_ICD_FILENAMES="${VK_ICD_FILENAMES:-/usr/share/vulkan/icd.d/lvp_icd.json}"
export WGPU_BACKEND="${WGPU_BACKEND:-vulkan}"

"$BIN" --width 1440 --height 900 --theme dark --view journal --headless-render "$OUT_DIR/screenshots/desktop_nocny2_journal.png" --frames 1
"$BIN" --width 1440 --height 900 --theme dark --view page --page "Projects/Native GUI Roadmap.md" --headless-render "$OUT_DIR/screenshots/desktop_nocny2_editor.png" --frames 1
"$BIN" --width 1440 --height 900 --theme dark --view page --page "Projects/Native GUI Roadmap.md" --inspector-tab links --demo-dirty --headless-render "$OUT_DIR/screenshots/desktop_nocny2_editor_dirty.png" --frames 1
"$BIN" --width 1440 --height 900 --theme dark --view page --page "Projects/Native GUI Roadmap.md" --demo-unsaved-modal --headless-render "$OUT_DIR/screenshots/desktop_nocny2_unsaved_modal.png" --frames 1
"$BIN" --width 1440 --height 900 --theme dark --view allPages --headless-render "$OUT_DIR/screenshots/desktop_nocny2_all_pages.png" --frames 1
"$BIN" --width 1440 --height 900 --theme dark --view tasks --headless-render "$OUT_DIR/screenshots/desktop_nocny2_tasks.png" --frames 1
"$BIN" --width 1440 --height 900 --theme dark --view search --query "Nocny" --headless-render "$OUT_DIR/screenshots/desktop_nocny2_search.png" --frames 1
"$BIN" --width 1440 --height 900 --theme dark --view agents --headless-render "$OUT_DIR/screenshots/desktop_nocny2_agents.png" --frames 1
"$BIN" --width 1440 --height 900 --theme dark --view settings --headless-render "$OUT_DIR/screenshots/desktop_nocny2_settings.png" --frames 1
"$BIN" --width 1440 --height 900 --theme light --view journal --headless-render "$OUT_DIR/screenshots/desktop_papier2_journal.png" --frames 1
"$BIN" --width 1440 --height 900 --theme light --view page --page "Projects/Native GUI Roadmap.md" --headless-render "$OUT_DIR/screenshots/desktop_papier2_editor.png" --frames 1
"$BIN" --width 1440 --height 900 --theme dark --lang pl --view journal --headless-render "$OUT_DIR/screenshots/desktop_nocny2_journal_pl.png" --frames 1
"$BIN" --width 1440 --height 900 --theme dark --view page --page "Projects/Native GUI Roadmap.md" --focus-mode --headless-render "$OUT_DIR/screenshots/desktop_nocny2_focus_mode.png" --frames 1
"$BIN" --width 820 --height 1024 --theme dark --view journal --headless-render "$OUT_DIR/screenshots/desktop_nocny2_tablet_820.png" --frames 1
"$BIN" --width 412 --height 915 --theme dark --view journal --headless-render "$OUT_DIR/screenshots/desktop_nocny2_narrow_412.png" --frames 1

echo "==> 4. Verifying rendered PNG pixel telemetry across all 15 Desktop views..."
python3 - "$OUT_DIR/screenshots" <<'PY'
import os, struct, sys, zlib

shot_dir = sys.argv[1]

def read_png_rgba(path):
    with open(path, "rb") as f:
        data = f.read()
    assert data[:8] == b"\x89PNG\r\n\x1a\n", f"{path}: invalid PNG magic"
    pos = 8
    w = h = bit_depth = color_type = None
    idat = bytearray()
    while pos < len(data):
        length = struct.unpack(">I", data[pos:pos+4])[0]
        ctype = data[pos+4:pos+8]
        chunk = data[pos+8:pos+8+length]
        pos += 12 + length
        if ctype == b"IHDR":
            w, h, bit_depth, color_type = struct.unpack(">IIBB", chunk[:10])
        elif ctype == b"IDAT":
            idat.extend(chunk)
        elif ctype == b"IEND":
            break
    assert w and h and bit_depth == 8 and color_type in (2, 6), f"{path}: unexpected format {(w,h,bit_depth,color_type)}"
    bpp = 4 if color_type == 6 else 3
    raw = zlib.decompress(bytes(idat))
    stride = w * bpp
    recon = bytearray(h * stride)
    src = 0
    for y in range(h):
        ftype = raw[src]
        src += 1
        row_off = y * stride
        for x in range(stride):
            v = raw[src + x]
            a = recon[row_off + x - bpp] if x >= bpp else 0
            b = recon[row_off - stride + x] if y > 0 else 0
            c = recon[row_off - stride + x - bpp] if (y > 0 and x >= bpp) else 0
            if ftype == 0:
                p = 0
            elif ftype == 1:
                p = a
            elif ftype == 2:
                p = b
            elif ftype == 3:
                p = (a + b) >> 1
            elif ftype == 4:
                pa = abs(b - c)
                pb = abs(a - c)
                pc = abs(a + b - 2 * c)
                p = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
            else:
                raise AssertionError(f"unknown png filter {ftype}")
            recon[row_off + x] = (v + p) & 0xff
        src += stride
    return w, h, bpp, recon

checks = [
    ("desktop_nocny2_journal.png", True, True, 1280, 800),
    ("desktop_nocny2_editor.png", True, True, 1280, 800),
    ("desktop_nocny2_editor_dirty.png", True, True, 1280, 800),
    ("desktop_nocny2_unsaved_modal.png", True, True, 1280, 800),
    ("desktop_nocny2_all_pages.png", True, True, 1280, 800),
    ("desktop_nocny2_tasks.png", True, True, 1280, 800),
    ("desktop_nocny2_search.png", True, True, 1280, 800),
    ("desktop_nocny2_agents.png", True, False, 1280, 800),
    ("desktop_nocny2_settings.png", True, True, 1280, 800),
    ("desktop_papier2_journal.png", False, True, 1280, 800),
    ("desktop_papier2_editor.png", False, True, 1280, 800),
    ("desktop_nocny2_journal_pl.png", True, True, 1280, 800),
    ("desktop_nocny2_focus_mode.png", True, False, 1280, 800),
    ("desktop_nocny2_tablet_820.png", True, True, 800, 900),
    ("desktop_nocny2_narrow_412.png", True, True, 400, 800),
]

for name, is_dark, require_coral, min_w, min_h in checks:
    path = os.path.join(shot_dir, name)
    assert os.path.isfile(path), f"missing screenshot {path}"
    w, h, bpp, px = read_png_rgba(path)
    assert w >= min_w and h >= min_h, f"{name}: unexpected size {w}x{h} (expected >= {min_w}x{min_h})"
    ground_hits = coral_hits = ink_hits = 0
    for y in range(0, h, 4):
        row = y * w * bpp
        for x in range(0, w, 4):
            off = row + x * bpp
            r, g, b = px[off], px[off+1], px[off+2]
            if is_dark:
                if r <= 12 and g <= 12 and b <= 18:
                    ground_hits += 1
                if r >= 220 and 90 <= g <= 155 and 80 <= b <= 130:
                    coral_hits += 1
                if r >= 185 and g >= 185 and b >= 195:
                    ink_hits += 1
            else:
                if r >= 245 and g >= 248 and b >= 250:
                    ground_hits += 1
                if 150 <= r <= 210 and 50 <= g <= 95 and 15 <= b <= 55:
                    coral_hits += 1
                if r <= 55 and g <= 60 and b <= 75:
                    ink_hits += 1
    print(f"PASS: {name} ({w}x{h}) ground={ground_hits} coral={coral_hits} ink={ink_hits}")
    assert ground_hits > 1000, f"{name}: missing expected ground pixels"
    if require_coral:
        assert coral_hits > 20, f"{name}: missing expected coral accent pixels"
    assert ink_hits > 100, f"{name}: missing rendered text ink pixels"
PY

echo "==> ALL 15 DESKTOP BLOOD pkg/ui VIEWS AND HEADLESS PNG VERIFICATIONS PASSED!"


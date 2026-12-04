#!/usr/bin/env bash
# check-atspi.sh's part inside the private session bus (dbus-run-session): at-spi2-core's bus and
# registry, assistive technology switched on, Xvfb, the gallery, pyatspi reading it.
set -euo pipefail
runtime=$(mktemp -d /tmp/atr-a11y.XXXXXX)
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done; rm -rf "$runtime"; }
trap cleanup EXIT
unset DISPLAY WAYLAND_DISPLAY AT_SPI_BUS_ADDRESS
export XDG_RUNTIME_DIR=$runtime
"$BRULION_ATSPI_CORE/libexec/at-spi-bus-launcher" --launch-immediately >"$runtime/launcher.log" 2>&1 &
pids+=($!)
sleep 0.5
"$BRULION_ATSPI_CORE/libexec/at-spi2-registryd" >"$runtime/registry.log" 2>&1 &
pids+=($!)
# Assistive technology on: AccessKit's adapter activates (org.a11y.Status IsEnabled).
dbus-send --session --print-reply --dest=org.a11y.Bus /org/a11y/bus org.freedesktop.DBus.Properties.Set \
    string:org.a11y.Status string:IsEnabled variant:boolean:true >/dev/null
display=:$((90 + RANDOM % 9))
"$XVFB" "$display" -screen 0 1280x1024x24 -nolisten tcp >"$runtime/xvfb.log" 2>&1 &
pids+=($!)
sleep 1
DISPLAY=$display "$GALLERY" --section 1 --run-for 25 >"$runtime/gallery.log" 2>&1 &
pids+=($!)
tree=""
for _ in $(seq 1 30); do
    sleep 0.5
    if tree=$("$BRULION_PYATSPI_PYTHON" "$ROOT/tests/atrament/freedesktop/atspi_tree.py" tree gallery Zapisz Szukaj 2>&1) \
        && grep -q "clicked" <<<"$tree"; then
        break
    fi
done
echo "$tree"
for want in "frame|Atrament — galeria|" "label|Ustawienia: przełącznik, wybór, suwak (controls.h)|" "|Sekcje|" "|Kontrolki|" "|Zapisz|" "slider|Rozmiar tekstu|" "|Szukaj|" "clicked" "focus True"; do
    grep -qF "$want" <<<"$tree" || { echo "missing: $want"; for l in gallery launcher registry; do echo "== $l"; cat "$runtime/$l.log"; done; exit 1; }
done
echo "AT-SPI: the gallery's tree read, a button clicked and a field focused through it"

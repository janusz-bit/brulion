#!/usr/bin/env bash
# A program's AT-SPI tree under a private D-Bus session with the accessibility bus on (and the
# headless sway): atspi.sh OUT.txt WAIT_SECONDS <command…>. ATSPI_CORE: at-spi2-core's store
# path; ATSPI_PYTHON: a python with pyatspi and pygobject; SWAY as for with-sway.sh.
set -euo pipefail
out="$1"; wait_s="$2"; shift 2
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
dbus-run-session -- bash -c '
  "$ATSPI_CORE/libexec/at-spi-bus-launcher" --launch-immediately >/dev/null 2>&1 &
  launcher=$!
  sleep 0.5
  # (No systemd user manager here to activate the registry: started by hand.)
  "$ATSPI_CORE/libexec/at-spi2-registryd" >/dev/null 2>&1 &
  registry=$!
  trap "kill \$registry \$launcher 2>/dev/null" EXIT
  export GI_TYPELIB_PATH="$ATSPI_CORE/lib/girepository-1.0${GI_TYPELIB_PATH:+:$GI_TYPELIB_PATH}"
  sleep 1
  busctl --user set-property org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled b true || true
  export QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1 NO_AT_BRIDGE=0
  "'"$here"'/with-sway.sh" bash -c "\"\$@\" & p=\$!; sleep '"$wait_s"'; \"$ATSPI_PYTHON/bin/python3\" \"'"$here"'/atspi-dump.py\" 14 80 > \"'"$out"'\" 2>&1; kill \$p; wait \$p 2>/dev/null || true" sh "$@"
' sh "$@"

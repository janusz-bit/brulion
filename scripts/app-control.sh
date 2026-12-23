#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# The real desktop app, started aside for an agent (or a person) to look at and drive: a profile
# and a notebook of its own, on Linux a display nobody sees (Xvfb) and a session bus of its own,
# and the remote control on (docs/CLI.md "Remote control"). It never opens on your screen, never
# meets a Brulion you are running and never touches your notes. The skill
# .agents/skills/app-control/SKILL.md tells an agent how to use it.
#
# Usage:
#   scripts/app-control.sh up [--name N] [--size WxH] [--lang pl|en|de] [--no-setup]
#                             [--app FILE] [--cli FILE] [-- <arguments for the app>]
#   scripts/app-control.sh cli [--name N] <brulion-cli arguments>   e.g. cli app find Zadania
#   scripts/app-control.sh shot [--name N] <file.png>               the window as a PNG
#   scripts/app-control.sh status [--name N]
#   scripts/app-control.sh env [--name N]                           the instance's environment
#   scripts/app-control.sh down [--name N] [--keep]
#   scripts/app-control.sh scenes <scenes.json> --out DIR [--app FILE] [--cli FILE] [--lang L]
#   scripts/app-control.sh diff <before-dir> <after-dir> --out DIR [--tolerance N] [--fail-on-change]
#   scripts/app-control.sh label <file.png> --source browser-build|mock [--theme dark|light] [--scene N]
#   scripts/app-control.sh up|scenes … (--pr N | --run ID | --commit SHA | --branch B | --local TARBALL)
#                                      [--wrap auto|yes|no]
#
#   --name N     which instance (default: main); several can run side by side, and every
#                checkout (git worktree) has its own
#   --size WxH   the window's size (default 1200x800); 412x915 is a phone's
#   --lang L     the language chosen in the first-run setup (default pl)
#   --no-setup   leave the first-run setup on screen instead of going through it
#   --app FILE   the app's binary (default: src-tauri/target/debug/brulion; build it with
#                `npm --prefix web run build` and
#                `(cd src-tauri && cargo build --bin brulion --features tauri/custom-protocol)`)
#   --cli FILE   brulion-cli (default: rust/target/{release,debug}/brulion-cli-rs, else
#                brulion-cli on PATH; `(cd rust && cargo build -p brulion-cli)`)
#   --keep       (down) keep the instance's profile and notebook for the next `up`
#   --pr N       (up, scenes) run the Linux desktop binary CI built for pull request N instead of
#                your own build: no compiler needed (scripts/ci-build.sh fetch downloads it, checks
#                it and, on NixOS, wraps it with its libraries); --run ID, --commit SHA and
#                --branch B pick a CI build by its run, its commit or a branch's newest, --local
#                TARBALL one you have already
#   --wrap W     (with --pr …) wrap the CI build for NixOS: auto (default: when /etc/NIXOS exists),
#                yes or no
#
# scenes   takes the pictures of a named list of scenes (scripts/app-control-scenes/core.json is
#          the shipped one) in both themes at the sizes the list names, one window size after
#          another: DIR/<scene>--<theme>--<WxH>.png, a label beside each (<picture>.png.json: real
#          app, commit, size, theme, runtime) and manifest.json. diff pairs the pictures of two
#          such folders by name and writes diff.json, diff.md and a picture of each change.
#          label writes the label of a picture taken some other way (browser build, mock). They
#          need Node 22 (nix develop has it); diff and label run anywhere, scenes where `up` does.
#
# `up` prints the notebook's folder: files written there show up in the app (its watcher), and
# `cli --vault <folder> …` reads and changes the notes without the window. Linux needs Xvfb and
# dbus-run-session (both in `nix develop`); on macOS the window opens on the screen; Windows has
# no control socket yet.
set -euo pipefail
script=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")
root=$(cd "$(dirname "$script")/.." && pwd)

die() {
  echo "app-control: $*" >&2
  exit 2
}

usage() {
  awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "$script"
}

command=${1:-}
[[ -n $command ]] || { usage; exit 2; }
shift
case $command in
  -h | --help) usage; exit 0 ;;
  up | cli | shot | status | env | down | scenes | diff | label) ;;
  *) die "unknown command $command (up, cli, shot, status, env, down, scenes, diff, label)" ;;
esac

# What compares and labels pictures needs no app: Node (22 or newer) alone.
need_node() {
  command -v node > /dev/null && node -e 'process.exit(Number(process.versions.node.split(".")[0]) >= 22 ? 0 : 1)' ||
    die "node (22 or newer) is not on PATH (nix develop has it)"
}
case $command in
  diff | label)
    need_node
    exec node "$root/scripts/app-control-scenes.mjs" "$command" "$@"
    ;;
esac

name=main
size=1200x800
lang=pl
setup=1
keep=0
app=""
cli=""
lang_given=0
wrap=""
fetch_args=()
rest=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    --name | --size | --lang | --app | --cli | --pr | --run | --commit | --branch | --local | --wrap)
      [[ $# -ge 2 ]] || die "$1 requires an argument"
      case "$1" in
        --name) name="$2" ;;
        --size) size="$2" ;;
        --lang) lang="$2"; lang_given=1 ;;
        --app) app="$2" ;;
        --cli) cli="$2" ;;
        --wrap) wrap="$2" ;;
        *) fetch_args+=("$1" "$2") ;;
      esac
      shift 2
      ;;
    --no-setup) setup=0; shift ;;
    --keep) keep=1; shift ;;
    --) shift; rest+=("$@"); break ;;
    *)
      # What follows belongs to the command (brulion-cli's own options start with a dash too).
      if [[ $command == cli || $command == shot ]]; then
        rest+=("$@")
        break
      fi
      # `scenes` hands what it does not know (the scene file, --out) to its runner.
      if [[ $command == scenes ]]; then
        rest+=("$1")
        shift
        continue
      fi
      die "unknown option $1"
      ;;
  esac
done
if [[ $command == scenes ]]; then
  [[ $name == main && $size == 1200x800 && $setup == 1 && $keep == 0 ]] ||
    die "scenes takes its window sizes from the scene file and names its instances itself (no --name, --size, --no-setup or --keep)"
fi
[[ $name =~ ^[A-Za-z0-9_-]{1,24}$ ]] || die "--name is 1-24 letters, digits, - or _"
[[ $size =~ ^[0-9]{3,5}x[0-9]{3,5}$ ]] || die "--size is <width>x<height>, e.g. 412x915"
[[ $lang =~ ^(pl|en|de)$ ]] || die "--lang is pl, en or de"

system=$(uname -s)
case $system in
  Linux | Darwin) ;;
  *) die "the app has a control socket on Linux and macOS only" ;;
esac

# A build CI made (scripts/ci-build.sh): its app and brulion-cli instead of the checkout's.
build_json=""
build_note=""
if [[ ${#fetch_args[@]} -gt 0 || -n $wrap ]]; then
  [[ $command == up || $command == scenes ]] || die "--pr, --run, --commit, --branch, --local and --wrap are options of up and scenes"
  [[ ${#fetch_args[@]} -eq 2 ]] || die "give exactly one of --pr N, --run ID, --commit SHA, --branch B, --local TARBALL (with --wrap)"
  [[ -z $app && -z $cli ]] || die "${fetch_args[0]} fetches the app and brulion-cli itself: do not give --app or --cli with it"
  folder=$("$root/scripts/ci-build.sh" fetch "${fetch_args[@]}" ${wrap:+--wrap "$wrap"}) || exit $?
  app=$folder/bin/brulion
  cli=$folder/bin/brulion-cli-rs
  build_json=$folder/build.json
  build_note="CI build of ${fetch_args[0]#--} ${fetch_args[1]}"
fi

# One folder per checkout and name that nobody else can read, with a short path: a socket's path
# is at most about a hundred bytes (104 on macOS, 108 on Linux), and macOS's own temporary folder
# alone takes half of that. So: the user's runtime folder, or a folder of the user's in /tmp.
if [[ -n ${XDG_RUNTIME_DIR:-} && -d $XDG_RUNTIME_DIR ]]; then
  base=$XDG_RUNTIME_DIR/brulion-app-control
else
  base=/tmp/brulion-ac-$(id -u)
fi
checkout=$(printf '%s' "$root" | cksum | cut -d' ' -f1)
dir=$base/$checkout-$name
home=$dir/home
run=$dir/run
# The app's control socket: `<BRULION_APP_INSTANCE>-control`.
instance=$run/app
socket=$instance-control

if [[ -z $app ]]; then
  app=$root/src-tauri/target/debug/brulion
fi
# An instance keeps driving with the brulion-cli it was started with (a CI build's, for `up --pr`).
if [[ -z $cli && -s $dir/cli ]]; then
  cli=$(< "$dir/cli")
fi
if [[ -z $cli ]]; then
  for candidate in "$root/rust/target/release/brulion-cli-rs" "$root/rust/target/debug/brulion-cli-rs"; do
    if [[ -x $candidate ]]; then
      cli=$candidate
      break
    fi
  done
  [[ -n $cli ]] || cli=$(command -v brulion-cli || true)
fi

display=""
if [[ -s $dir/display ]]; then
  display=":$(tr -d '[:space:]' < "$dir/display")"
fi

# Runs a command in the instance's environment.
in_instance() {
  local vars=(
    "HOME=$home"
    "XDG_CONFIG_HOME=$home/.config"
    "XDG_DATA_HOME=$home/.local/share"
    "XDG_CACHE_HOME=$home/.cache"
    "XDG_STATE_HOME=$home/.local/state"
    "XDG_RUNTIME_DIR=$run"
    "BRULION_APP_INSTANCE=$instance"
    "BRULION_ISOLATED_PROFILE=1"
  )
  if [[ $system == Darwin ]]; then
    # Where WebKit keeps the page's storage: it asks the system for the home folder, not HOME.
    vars+=("CFFIXED_USER_HOME=$home")
  fi
  if [[ $system == Linux ]]; then
    vars+=(
      "DISPLAY=$display"
      "GDK_BACKEND=x11"
      "WEBKIT_DISABLE_DMABUF_RENDERER=1"
      "LIBGL_ALWAYS_SOFTWARE=1"
      "NO_AT_BRIDGE=1"
    )
  fi
  env -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS "${vars[@]}" "$@"
}

run_cli() {
  [[ -n $cli && -x $cli ]] || die "no brulion-cli (build it: (cd rust && cargo build -p brulion-cli), or --cli FILE)"
  in_instance "$cli" "$@"
}

alive() {
  [[ -s $1 ]] && kill -0 "$(cat "$1")" 2> /dev/null
}

case $command in
  up)
    alive "$dir/app.pid" && die "instance $name runs already (scripts/app-control.sh down --name $name)"
    [[ -x $app ]] || die "no app at $app (build it, or --app FILE)"
    [[ -n $cli && -x $cli ]] || die "no brulion-cli (build it: (cd rust && cargo build -p brulion-cli), or --cli FILE)"
    [[ $(printf '%s' "$socket" | wc -c) -le 100 ]] ||
      die "the instance's folder is too deep for a socket ($socket): use a shorter --name"
    mkdir -p "$base"
    # In /tmp anybody may have made a folder of that name first.
    [[ -O $base ]] || die "$base belongs to somebody else"
    mkdir -p "$home" "$run"
    chmod 700 "$base" "$dir" "$run"
    printf '%s\n' "$cli" > "$dir/cli"

    launcher=()
    if [[ $system == Linux ]]; then
      for tool in Xvfb dbus-run-session setsid; do
        command -v "$tool" > /dev/null || die "$tool is not on PATH (nix develop has it)"
      done
      width=${size%x*}
      height=${size#*x}
      screen="$((width > 1280 ? width : 1280))x$((height > 800 ? height : 800))x24"
      : > "$dir/display"
      # 96 dpi: one pixel of the page is one pixel of the window.
      setsid Xvfb -displayfd 3 -screen 0 "$screen" -dpi 96 -nolisten tcp \
        3> "$dir/display" > "$dir/xvfb.log" 2>&1 < /dev/null &
      echo $! > "$dir/xvfb.pid"
      for _ in $(seq 100); do
        [[ -s $dir/display ]] && break
        alive "$dir/xvfb.pid" || { cat "$dir/xvfb.log" >&2; die "Xvfb did not start"; }
        sleep 0.1
      done
      [[ -s $dir/display ]] || die "Xvfb gave no display"
      display=":$(tr -d '[:space:]' < "$dir/display")"
      # A session of its own: `down` ends the app, the bus and everything the bus woke.
      launcher=(setsid dbus-run-session --)
    fi

    in_instance ${launcher[@]+"${launcher[@]}"} "$app" --remote-control --size "$size" \
      ${rest[@]+"${rest[@]}"} > "$dir/app.log" 2>&1 < /dev/null &
    echo $! > "$dir/app.pid"

    ready=0
    for _ in $(seq 300); do
      # Read the whole answer first: under pipefail `… | grep -q` stops reading at the first
      # match, and an answer bigger than a pipe's buffer then ends brulion-cli with SIGPIPE.
      if state=$(run_cli app state 2> /dev/null) && [[ $state == *'"window"'* ]]; then
        ready=1
        break
      fi
      alive "$dir/app.pid" || break
      sleep 0.3
    done
    if [[ $ready != 1 ]]; then
      tail -n 30 "$dir/app.log" >&2 || true
      if alive "$dir/app.pid"; then
        why="it runs, but its window does not answer"
        [[ -S $socket ]] || why="it runs, but has no control socket at $socket"
      else
        why="it ended"
      fi
      "$script" down --name "$name" > /dev/null 2>&1 || true
      die "the app did not come up: $why (its last output is above)"
    fi

    if [[ $setup == 1 ]] && run_cli app wait --object-name intro-view --timeout 3000 > /dev/null 2>&1; then
      run_cli app click --object-name "intro-lang-$lang" > /dev/null
      for _ in 1 2 3 4; do
        run_cli app click --object-name intro-next-btn > /dev/null
      done
      run_cli app wait --object-name intro-view --gone > /dev/null
      run_cli app wait --idle > /dev/null || true
    fi

    echo "Brulion runs (instance $name, window $size)."
    [[ -z $build_note ]] || echo "  build:      $build_note ($(python3 -I -c 'import json, sys; b = json.load(open(sys.argv[1], encoding="utf-8")); print("commit", (b.get("head") or "unknown")[:12] + ", arch", b.get("arch", "?") + ", CI run", b.get("ciRun"))' "$build_json" 2> /dev/null || echo "no build.json"))"
    echo "  notebook:   $home/Brulion"
    echo "  drive it:   scripts/app-control.sh cli${name:+ --name $name} app state | find | click | type | key | wait …"
    echo "  picture:    scripts/app-control.sh shot${name:+ --name $name} <file.png>"
    echo "  stop it:    scripts/app-control.sh down${name:+ --name $name}"
    ;;

  scenes)
    need_node
    [[ ${#rest[@]} -gt 0 ]] || die "scenes needs a scene file and --out DIR (scripts/app-control-scenes/core.json is the shipped list)"
    [[ -x $app ]] || die "no app at $app (build it, or --app FILE, or --pr N)"
    [[ -n $cli && -x $cli ]] || die "no brulion-cli (build it: (cd rust && cargo build -p brulion-cli), or --cli FILE)"
    runner=(node "$root/scripts/app-control-scenes.mjs" scenes "${rest[@]}" --app "$app" --cli "$cli")
    [[ $lang_given == 0 ]] || runner+=(--lang "$lang")
    [[ -z $build_json ]] || runner+=(--build-json "$build_json")
    exec "${runner[@]}"
    ;;

  cli)
    [[ ${#rest[@]} -gt 0 ]] || die "cli needs brulion-cli's arguments (e.g. cli app state)"
    run_cli "${rest[@]}"
    ;;

  shot)
    [[ ${#rest[@]} -eq 1 ]] || die "shot needs one file name (.png)"
    file=${rest[0]}
    [[ $file == *.png ]] || die "the picture is a .png file"
    folder=$(cd "$(dirname "$file")" 2> /dev/null && pwd) || die "the folder of $file does not exist"
    run_cli app screenshot "$folder/$(basename "$file")" > /dev/null
    echo "$folder/$(basename "$file")"
    ;;

  status)
    if alive "$dir/app.pid"; then
      echo "instance $name runs (notebook $home/Brulion)"
      run_cli app state
    else
      echo "instance $name does not run"
      exit 1
    fi
    ;;

  env)
    in_instance env | grep -E '^(HOME|CFFIXED_USER_HOME|XDG_(CONFIG|DATA|CACHE|STATE)_HOME|XDG_RUNTIME_DIR|BRULION_APP_INSTANCE|BRULION_ISOLATED_PROFILE|DISPLAY|GDK_BACKEND|WEBKIT_DISABLE_DMABUF_RENDERER|LIBGL_ALWAYS_SOFTWARE|NO_AT_BRIDGE)=' |
      sed -e "s/'/'\\\\''/g" -e "s/^\([^=]*\)=\(.*\)$/export \1='\2'/"
    ;;

  down)
    if alive "$dir/app.pid"; then
      run_cli app quit > /dev/null 2>&1 || true
      pid=$(cat "$dir/app.pid")
      for _ in $(seq 50); do
        kill -0 "$pid" 2> /dev/null || break
        sleep 0.1
      done
      # Whatever is left of its session (Linux: the group `setsid` made) or of the app itself.
      kill -TERM -- "-$pid" 2> /dev/null || kill -TERM "$pid" 2> /dev/null || true
    fi
    if alive "$dir/xvfb.pid"; then
      kill "$(cat "$dir/xvfb.pid")" 2> /dev/null || true
    fi
    if [[ $keep == 1 ]]; then
      rm -f "$dir/app.pid" "$dir/xvfb.pid" "$dir/display"
      echo "instance $name stopped (its profile and notebook stay in $home)"
    else
      # Only ever this instance's own folder under the control folder.
      if [[ -d $dir && $dir == "$base"/* ]]; then
        rm -rf "$dir"
      fi
      echo "instance $name stopped and removed"
    fi
    ;;
esac

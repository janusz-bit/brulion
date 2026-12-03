# Runs of the app side by side for the QML smoke tests (tests/app/*/qml-smoke.sh), sourced by them.
# Each run of a route is a separate app with its own home, so they need not wait for each other:
# SMOKE_JOBS of them at once (default 4; ctest gives the test as many processors, PROCESSORS),
# their reports printed in the order the runs were started.
#
#   smoke_run <work dir> <function> [args…]   # the function in the background, in a folder of its own
#                                             # ($run: <work dir>/runs/<n>); its exit status counts
#                                             # its failures
#   smoke_wait                                # waits for every run; sets smoke_failed
smoke_jobs="${SMOKE_JOBS:-4}"
smoke_count=0
smoke_runs_dir=""

smoke_run() {
  local work="$1"; shift
  smoke_runs_dir="$work/runs"
  local run="$smoke_runs_dir/$smoke_count"
  rm -rf "$run"
  mkdir -p "$run"
  while (( $(jobs -rp | wc -l) >= smoke_jobs )); do
    wait -n || true
  done
  ( run="$run" "$@" > "$run/report.txt" 2>&1; echo $? > "$run/status" ) &
  smoke_count=$((smoke_count + 1))
}

smoke_wait() {
  wait
  smoke_failed=0
  local i status
  for (( i = 0; i < smoke_count; i++ )); do
    cat "$smoke_runs_dir/$i/report.txt"
    status=$(cat "$smoke_runs_dir/$i/status" 2>/dev/null || echo 1)
    smoke_failed=$((smoke_failed + status))
  done
}

#!/usr/bin/env bash
# Configure (if needed), build and optionally test — serialised machine-wide with a lock, so
# parallel agents on the low-memory dev machine never run two compilations at once.
#
#   scripts/dev-build.sh                       # build everything in ./build
#   scripts/dev-build.sh -t tst_dates          # build + run tests matching the regex
#   BUILD_DIR=build-x scripts/dev-build.sh     # other build directory
#   JOBS=4 scripts/dev-build.sh                # other number of parallel compiles (default: one per
#                                              # core, at most one per 1.5 GB of memory: 2 on the Pi 4)
#   TEST_JOBS=4 scripts/dev-build.sh -t tst_   # tests at once (default: JOBS; ctest's PROCESSORS count)
#   BRULION_CLANG=1 BUILD_DIR=build-clang scripts/dev-build.sh   # Clang even outside the dev shell
#
# Must be run inside `nix develop` (provides Qt, cmake, ninja, ccache and Clang: its `cc` / `c++`
# are nixpkgs' Clang over GCC's libstdc++ linking with lld, the compiler of the Nix package and of
# every other build — docs/PERFORMANCE.md "GCC or Clang", "Build times"). A Debug build is -O0 with
# precompiled headers (cmake/BrulionPch.cmake).
#
# BRULION_CLANG=1 configures a new build directory with Clang whatever `c++` is: the dev shell's,
# else the flake's own (nixpkgs#clang of flake.lock, with GNU ld). The compiler of an existing build
# directory never changes (one configured with GCC before 2026-11-19 stays GCC): use a new BUILD_DIR.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

# The lock covers configuring and compiling only, not the tests (they run after it is let go, so
# a long test run never holds up another agent's build). A fixed path, not $TMPDIR: `nix develop`
# gives every shell its own TMPDIR (/tmp/nix-shell.XXXXXX), which would make the lock per shell
# instead of machine-wide. A lock file another user owns is skipped with a warning.
lock_fd=""
if [[ -z "${BRULION_BUILD_LOCKED:-}" ]] && command -v flock >/dev/null 2>&1; then
  lock_file="${BRULION_BUILD_LOCK:-/tmp/brulion-build.lock}"
  if exec {lock_fd}>>"$lock_file" 2>/dev/null; then
    export BRULION_BUILD_LOCKED=1 # a build this one starts (a script it runs) takes no lock of its own
    if ! flock -n "$lock_fd"; then
      echo "dev-build: waiting for another build (${lock_file})" >&2
      flock "$lock_fd"
    fi
  else
    echo "dev-build: cannot open ${lock_file}; building without the machine-wide lock" >&2
    lock_fd=""
  fi
fi

tests=""
targets=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    -t) tests="$2"; shift 2 ;;
    *) targets+=("$1"); shift ;;
  esac
done

build_dir="${BUILD_DIR:-build}"
# One compile per core, but no more than one per 1.5 GB of memory (a Debug compile of the app's
# QML takes up to ~1 GB): 16 on a 16-thread, 32 GB machine, 2 on the Raspberry Pi 4 (3.7 GB).
default_jobs() {
  local cores mem_kb by_mem
  cores=$(nproc 2>/dev/null || echo 2)
  mem_kb=$(awk '/^MemTotal:/ {print $2}' /proc/meminfo 2>/dev/null || echo 0)
  by_mem=$(( mem_kb / 1500000 ))
  (( by_mem < 1 )) && by_mem=1
  echo $(( cores < by_mem ? cores : by_mem ))
}
jobs="${JOBS:-$(default_jobs)}"
test_jobs="${TEST_JOBS:-${jobs}}"

if [[ ! -f "${build_dir}/build.ninja" ]]; then
  if [[ -n "${BRULION_CLANG:-}" ]]; then
    # The dev shell's own Clang (it links with lld: flake.nix brulionStdenv), else the flake's.
    shell_cxx=$(command -v c++ || true)
    if [[ -n $shell_cxx && -x $(dirname "$shell_cxx")/clang++ ]] && "$shell_cxx" --version 2>/dev/null | grep -q clang; then
      shell_bin=$(dirname "$shell_cxx")
      export CC="${shell_bin}/clang" CXX="${shell_bin}/clang++"
    else
      clang_dir=$(nix build --no-link --print-out-paths --inputs-from . nixpkgs#clang)
      export CC="${clang_dir}/bin/clang" CXX="${clang_dir}/bin/clang++"
    fi
  fi
  cmake -S . -B "${build_dir}" -G Ninja -DCMAKE_BUILD_TYPE=Debug \
    -DCMAKE_CXX_COMPILER_LAUNCHER=ccache -DBRULION_WERROR=ON
elif [[ -n "${BRULION_CLANG:-}" ]] && ! grep -q '^CMAKE_CXX_COMPILER:.*clang++' "${build_dir}/CMakeCache.txt"; then
  echo "dev-build: ${build_dir} was configured with another compiler; BRULION_CLANG=1 needs a new BUILD_DIR" >&2
  exit 2
fi

if [[ ${#targets[@]} -gt 0 ]]; then
  cmake --build "${build_dir}" -j "${jobs}" --target "${targets[@]}"
else
  cmake --build "${build_dir}" -j "${jobs}"
fi

if [[ -n "${lock_fd}" ]]; then
  exec {lock_fd}>&-
fi

if [[ -n "${tests}" ]]; then
  QT_QPA_PLATFORM=offscreen ctest --test-dir "${build_dir}" --output-on-failure -j "${test_jobs}" -R "${tests}"
fi

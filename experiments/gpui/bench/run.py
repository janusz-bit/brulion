#!/usr/bin/env python3
"""The page scenario of docs/GPUI-EVALUATION.md, run N times per variant, interleaved.

Each round runs every variant once, in an order rotated by the round (so no variant always runs
first or right after another), each in its own headless sway (bench/with-sway.sh), pinned to the
same CPUs (taskset), with the load average written down before it. Every run writes the JSON
lines of bench.rs / tests/bench/bench_atrament_window.cpp; `summary` takes the medians and the
spread (min–max) over the runs.

  run.py run --runs 5 --out DIR [--cpus 0-11] [--variants gpui,atrament-wayland,…]
  run.py summary DIR… [--markdown]

Run inside Brulion's dev shell (`nix develop`: Qt's plugins for the qt variants), with SWAY set
to sway's binary and GPUI_LD_LIBRARY_PATH to the prototype's dev shell's LD_LIBRARY_PATH.
"""
import argparse
import json
import os
import statistics
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
PROTO = HERE.parent
ROOT = PROTO.parent.parent
PAGE = PROTO / "data" / "page-1000.md"
ATRAMENT = Path(os.environ.get("ATRAMENT_BENCH", ROOT / "build-bench" / "tests" / "bench" / "bench_atrament_window"))
GPUI = PROTO / "target" / "bench-profile" / "brulion-gpui-page"
INTEL_VK = "8086:a78b"  # the Intel iGPU of the measuring machine (Mesa's Vulkan device select)


def variants(out):
    gpui_env = ["env", "LD_LIBRARY_PATH=" + os.environ.get("GPUI_LD_LIBRARY_PATH", ""),
                "MESA_VK_DEVICE_SELECT=" + INTEL_VK, "BRULION_BENCH=" + str(out)]
    return {
        "gpui": gpui_env + [str(GPUI), str(PAGE)],
        "atrament-wayland": [str(ATRAMENT), "--host", "wayland", "--json", str(out)],
        # (The Intel iGPU, as GPUI's runs: only its Vulkan driver offered.)
        "atrament-wayland-gpu": ["env", "BRULION_ATRAMENT_RENDERER=gpu", "BRULION_WEBGPU_BACKEND=vulkan",
                                 "VK_ICD_FILENAMES=/run/opengl-driver/share/vulkan/icd.d/intel_icd.x86_64.json", str(ATRAMENT), "--host", "wayland", "--json",
                                 str(out)],
        "atrament-qt-gpu": ["env", "QT_QPA_PLATFORM=wayland", str(ATRAMENT), "--host", "qt", "--json", str(out)],
        "atrament-qt-cpu": ["env", "QT_QPA_PLATFORM=wayland", "BRULION_ATRAMENT_RENDERER=cpu", str(ATRAMENT),
                            "--host", "qt", "--json", str(out)],
    }


def run(args):
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    names = args.variants.split(",")
    log = open(out / "runs.log", "a")
    for r in range(args.runs):
        order = names[r % len(names):] + names[:r % len(names)]
        for name in order:
            path = out / f"{name}-{r + 1}.jsonl"
            cmd = ["taskset", "-c", args.cpus, str(HERE / "with-sway.sh"), "timeout", "180"] + variants(path)[name]
            load = os.getloadavg()
            t = time.time()
            p = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
            line = f"round {r + 1} {name}: exit {p.returncode}, {time.time() - t:.1f} s, load {load[0]:.2f} {load[1]:.2f} {load[2]:.2f}"
            print(line, flush=True)
            log.write(line + "\n")
            if p.returncode != 0:
                log.write(p.stderr[-2000:] + "\n")
            with open(path, "a") as f:
                f.write(json.dumps({"event": "load", "loadavg": load}) + "\n")
            time.sleep(1)


def metrics(path):
    """One run's numbers, flat: name → value."""
    m = {}
    mem = {}
    for line in open(path):
        e = json.loads(line)
        ev = e["event"]
        if ev == "memory":
            mem[e["at"]] = e
            for k in ("rss_kb", "pss_kb", "private_kb", "heap_kb"):
                m[f"mem.{e['at']}.{k}"] = e[k]
        elif ev == "start":
            m["start.main_to_first_frame_ms"] = e["main_to_first_frame_ms"]
        elif ev == "open":
            m["open.first_frame_ms"] = e["page_to_first_frame_ms"]
        elif ev == "pass":
            for k in ("input_to_present_ms", "work_ms", "scene_ms", "present_ms", "request_layout_ms", "prepaint_ms",
                      "paint_ms", "scene_minsns", "present_minsns"):
                if e.get(k):
                    for q in ("p50", "p95", "max"):
                        m[f"{e['name']}.{k}.{q}"] = e[k][q]
            m[f"{e['name']}.cpu_ms_per_step"] = e["cpu_ms_per_step"]
            if "ui_thread_minsns_per_step" in e:
                m[f"{e['name']}.ui_thread_minsns_per_step"] = e["ui_thread_minsns_per_step"]
            m[f"{e['name']}.steps"] = e["steps"]
        elif ev == "typing":
            for q in ("p50", "p95", "max"):
                m[f"typing.{q}"] = e["input_to_present_ms"][q]
            m["typing.ok"] = 1 if e["typed_ok"] else 0
        elif ev == "load":
            m["load1"] = e["loadavg"][0]
    if "empty" in mem and "opened" in mem:
        for k in ("rss_kb", "private_kb", "heap_kb"):
            m[f"delta.opened.{k}"] = mem["opened"][k] - mem["empty"][k]
            if "pass1" in mem:
                m[f"delta.pass1_per_block_b.{k}"] = (mem["pass1"][k] - mem["opened"][k]) * 1024 / 1000
            if "pass2" in mem:
                m[f"delta.pass2_per_block_b.{k}"] = (mem["pass2"][k] - mem["pass1"][k]) * 1024 / 1000
    return m


def summary(args):
    runs = {}
    for d in args.dirs:
        for p in sorted(Path(d).glob("*.jsonl")):
            name = p.stem.rsplit("-", 1)[0]
            try:
                m = metrics(p)
            except (json.JSONDecodeError, KeyError):
                continue
            if "typing.ok" not in m:
                continue  # an unfinished run
            runs.setdefault(name, []).append(m)
    keys = sorted({k for ms in runs.values() for m in ms for k in m})
    names = sorted(runs)
    result = {}
    for k in keys:
        row = {}
        for n in names:
            vals = [m[k] for m in runs[n] if k in m]
            if vals:
                row[n] = {"median": statistics.median(vals), "min": min(vals), "max": max(vals), "n": len(vals)}
        result[k] = row
    if args.markdown:
        print("| metric | " + " | ".join(names) + " |")
        print("|---|" + "---:|" * len(names))
        for k in keys:
            cells = []
            for n in names:
                c = result[k].get(n)
                cells.append("" if not c else f"{c['median']:.3g} ({c['min']:.3g}–{c['max']:.3g})")
            print(f"| {k} | " + " | ".join(cells) + " |")
    else:
        json.dump({"runs": {n: len(v) for n, v in runs.items()}, "metrics": result}, sys.stdout, indent=1)


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run")
    r.add_argument("--runs", type=int, default=5)
    r.add_argument("--out", required=True)
    r.add_argument("--cpus", default="0-11")
    r.add_argument("--variants", default="gpui,atrament-wayland,atrament-qt-gpu,atrament-qt-cpu")
    s = sub.add_parser("summary")
    s.add_argument("dirs", nargs="+")
    s.add_argument("--markdown", action="store_true")
    a = ap.parse_args()
    run(a) if a.cmd == "run" else summary(a)


if __name__ == "__main__":
    main()

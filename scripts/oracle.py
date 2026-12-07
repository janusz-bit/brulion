#!/usr/bin/env python3
"""Records the C++ oracles' answers again for the Rust differential tests (docs/RUST.md, R6).

Used by .github/workflows/oracle.yml; `plan` only reads files (no Qt, no compiler), so the
recipes can be checked anywhere.

    scripts/oracle.py plan <request file> <plan folder>
    scripts/oracle.py run  <plan folder> <build folder> <output folder>

`plan` reads the request (one line per oracle: `<crate> <generator.py> <count> <output path in the
repository> [seed]`; count `-` for a generator that takes only the oracle and writes its own
fixture, as brulion-spell's) and, for each oracle's C++ program, the build recipe in the header
comment of its .cpp (the `clang++ …` command). The recipe becomes a CMake target linked against
the CMake targets whose libraries the recipe names (`build-clang/src/core/*/*.a` → every static
library built in a folder `src/core/<x>/`), so the link line, the Rust bridge and the Qt modules
come from the project's own CMake. It writes `<plan folder>/oracles.cmake` (one
`brulion_oracle(…)` call per program), `targets.txt` and `plan.json`.

`run` runs every generator on its built oracle (TZ=UTC unless the header names another zone,
QT_QPA_PLATFORM=offscreen, fresh HOME and XDG folders) and puts every output file at its
repository path under the output folder.
"""

import glob
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile

CRATES = "rust/crates"


class Failure(Exception):
    pass


def read_request(path):
    entries = []
    with open(path, encoding="utf-8") as f:
        for number, raw in enumerate(f, 1):
            line = raw.split("#", 1)[0].strip()
            if not line:
                continue
            where = f"{path}:{number}"
            fields = line.split()
            if len(fields) not in (4, 5):
                raise Failure(f"{where}: expected `<crate> <generator.py> <count> <output> [seed]`: {line!r}")
            crate, generator, count, out = fields[:4]
            seed = fields[4] if len(fields) == 5 else None
            if not re.fullmatch(r"[a-z0-9-]+", crate) or not os.path.isdir(f"{CRATES}/{crate}/tests"):
                raise Failure(f"{where}: no crate {crate!r} with tests")
            if not re.fullmatch(r"[A-Za-z0-9_./-]+\.py", generator) or ".." in generator.split("/"):
                raise Failure(f"{where}: bad generator {generator!r}")
            if not (count == "-" or count.isdigit()):
                raise Failure(f"{where}: the count is a number or - (got {count!r})")
            if seed is not None and (count == "-" or not re.fullmatch(r"-?\d+", seed)):
                raise Failure(f"{where}: a seed is a number, and only with a count")
            if (not re.fullmatch(r"[A-Za-z0-9_./-]+", out) or ".." in out.split("/")
                    or not out.startswith(f"{CRATES}/")):
                raise Failure(f"{where}: the output path is a path under {CRATES}/ (got {out!r})")
            candidates = [f"{CRATES}/{crate}/tests/oracle/{generator}", f"{CRATES}/{crate}/tests/{generator}",
                          generator]
            found = next((c for c in candidates if os.path.isfile(c)), None)
            if found is None:
                raise Failure(f"{where}: generator {generator!r} not found (looked in {candidates})")
            folder, name = os.path.split(found)
            stem = os.path.splitext(name)[0]
            cpp = next((p for p in (f"{folder}/{stem}.cpp", f"{folder}/oracle.cpp") if os.path.isfile(p)), None)
            if cpp is None:
                raise Failure(f"{where}: no {stem}.cpp or oracle.cpp next to {found}")
            entries.append({"crate": crate, "generator": found, "cpp": cpp,
                            "count": None if count == "-" else int(count), "out": out, "seed": seed})
    if not entries:
        raise Failure(f"{path}: no oracle requested")
    return entries


def header_command(cpp):
    """The recipe of a header comment: the `clang++ …` command, the variables it uses, the header."""
    lines = []
    with open(cpp, encoding="utf-8") as f:
        for raw in f:
            if not raw.startswith("//"):
                break
            lines.append(raw[2:].strip())
    variables = {"B": "build", "S": "src/core"}
    for text in lines:
        m = re.fullmatch(r"([A-Za-z]+)=(\S+)", text)
        if m:
            variables[m.group(1)] = m.group(2)
    start = next((i for i, text in enumerate(lines) if "clang++" in text), None)
    if start is None:
        raise Failure(f"{cpp}: no `clang++` recipe in the header comment")
    parts = []
    for text in lines[start:]:
        if text.endswith("\\"):
            parts.append(text[:-1].strip())
            continue
        parts.append(text)
        break
    command = " ".join(parts).split("(+", 1)[0]
    return command, variables, "\n".join(lines)


def expand_braces(text):
    m = re.search(r"\{([^{}]*,[^{}]*)\}", text)
    if not m:
        return [text]
    out = []
    for option in m.group(1).split(","):
        out.extend(expand_braces(text[: m.start()] + option + text[m.end():]))
    return out


def glob_regex(path):
    """A CMake regex for a library's path relative to the build folder, from a glob."""
    out = []
    for ch in path:
        if ch == "*":
            out.append("[^/]*")
        elif ch == "?":
            out.append("[^/]")
        elif ch in ".[]()+^$|\\":
            out.append("\\" + ch)
        else:
            out.append(ch)
    return "^" + "".join(out) + "$"


def parse_recipe(cpp):
    command, variables, header = header_command(cpp)
    qt = ["Core"]
    for m in re.finditer(r"\$\(pkg-config --(?:cflags|libs) ([^)]*)\)", command):
        for module in m.group(1).split():
            if not module.startswith("Qt6"):
                raise Failure(f"{cpp}: pkg-config module {module!r}: only Qt6… is understood")
            if module[3:] not in qt:
                qt.append(module[3:])
    command = re.sub(r"\$\(pkg-config [^)]*\)", " ", command)

    def variable(m):
        name = m.group(1) or m.group(2)
        if name not in variables:
            raise Failure(f"{cpp}: the recipe uses ${name}, which its header does not set")
        return variables[name]

    command = re.sub(r"\$(?:\{(\w+)\}|(\w+))", variable, command)
    tokens = shlex.split(command)
    base = os.path.basename(cpp)
    includes, definitions, sources, libraries = [], [], [], []
    i = 0
    while i < len(tokens):
        token = tokens[i]
        i += 1
        if token == "-I" and i < len(tokens):
            includes.append(tokens[i])
            i += 1
        elif token.startswith("-I"):
            includes.append(token[2:])
        elif token.startswith("-D"):
            definitions.append(token[2:])
        elif token == "-o":
            i += 1
        elif token.endswith(".cpp"):
            if "/" not in token and token == base:
                token = cpp
            for expanded in expand_braces(token):
                found = sorted(glob.glob(expanded))
                if not found:
                    raise Failure(f"{cpp}: the recipe's source {expanded!r} matches no file")
                sources.extend(found)
        elif token.endswith(".a"):
            for expanded in expand_braces(token):
                relative = re.sub(r"^(?:build-clang|build|B)/", "", expanded)
                libraries.append(glob_regex(relative))
    if cpp not in sources:
        raise Failure(f"{cpp}: the recipe does not compile the oracle itself")
    return {"sources": sources, "includes": includes, "definitions": definitions, "libraries": libraries,
            "qt": qt, "header": header}


def header_environment(header):
    env = {}
    for m in re.finditer(r"\b(TZ|QT_QPA_PLATFORM)=([A-Za-z0-9_/+-]+)", header):
        env.setdefault(m.group(1), m.group(2))
    return env


def cmake_argument(text):
    if "]=]" in text:
        raise Failure(f"cannot quote {text!r}")
    return f"[=[{text}]=]"


def cmake_path(path):
    """A path of the repository (or absolute) as a quoted CMake argument."""
    if not re.fullmatch(r"[A-Za-z0-9_./+-]+", path):
        raise Failure(f"unexpected characters in the path {path!r}")
    return '"' + (path if os.path.isabs(path) else "${CMAKE_SOURCE_DIR}/" + path) + '"'


def plan(request, folder):
    entries = read_request(request)
    os.makedirs(folder, exist_ok=True)
    programs = {}
    calls = []
    for entry in entries:
        cpp = entry["cpp"]
        if cpp not in programs:
            recipe = parse_recipe(cpp)
            name = f"oracle_{len(programs)}"
            programs[cpp] = {"target": name, "env": header_environment(recipe["header"])}
            calls.append(
                f"brulion_oracle({name}\n"
                f"    SOURCES {' '.join(cmake_path(s) for s in recipe['sources'])}\n"
                f"    INCLUDES {' '.join(cmake_path(s) for s in recipe['includes'])}\n"
                f"    DEFINITIONS {' '.join(cmake_argument(d) for d in recipe['definitions'])}\n"
                f"    LIBRARIES {' '.join(cmake_argument(r) for r in recipe['libraries'])}\n"
                f"    QT {' '.join(recipe['qt'])})\n")
            print(f"{cpp}: {name}: {len(recipe['sources'])} source(s), {len(recipe['libraries'])} library "
                  f"pattern(s), Qt {' '.join(recipe['qt'])}")
        entry["target"] = programs[cpp]["target"]
        entry["env"] = programs[cpp]["env"]
    with open(os.path.join(folder, "oracles.cmake"), "w", encoding="utf-8") as f:
        f.write("# Generated by scripts/oracle.py plan.\n" + "\n".join(calls))
    with open(os.path.join(folder, "plan.json"), "w", encoding="utf-8") as f:
        json.dump(entries, f, indent=1)
    with open(os.path.join(folder, "targets.txt"), "w", encoding="utf-8") as f:
        f.write(" ".join(p["target"] for p in programs.values()) + "\n")


def run(folder, build, out_root):
    with open(os.path.join(folder, "plan.json"), encoding="utf-8") as f:
        entries = json.load(f)
    root = os.getcwd()
    failed = []
    for entry in entries:
        exe = os.path.join(root, build, "oracle", entry["target"])
        out = entry["out"]
        destination = os.path.join(root, out_root, out)
        os.makedirs(os.path.dirname(destination), exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="oracle-home-") as home:
            env = dict(os.environ, TZ="UTC", QT_QPA_PLATFORM="offscreen", HOME=home,
                       XDG_CONFIG_HOME=os.path.join(home, "config"), XDG_DATA_HOME=os.path.join(home, "data"),
                       XDG_CACHE_HOME=os.path.join(home, "cache"), XDG_RUNTIME_DIR=os.path.join(home, "run"),
                       ASAN_OPTIONS="detect_leaks=0", UBSAN_OPTIONS="print_stacktrace=1")
            env.update(entry["env"])
            for d in ("config", "data", "cache", "run"):
                os.makedirs(os.path.join(home, d), exist_ok=True)
            os.chmod(os.path.join(home, "run"), 0o700)
            if entry["count"] is None:
                # The generator writes its fixture where it belongs: the requested path.
                if os.path.exists(out):
                    os.remove(out)
                command = ["python3", "-I", entry["generator"], exe]
                target = out
            else:
                command = ["python3", "-I", entry["generator"], exe, str(entry["count"]), destination]
                if entry["seed"] is not None:
                    command.append(entry["seed"])
                target = destination
            print("+", " ".join(command), flush=True)
            result = subprocess.run(command, env=env, check=False)
            if result.returncode != 0 or not os.path.isfile(target):
                print(f"::error title=oracle failed::{entry['generator']} (exit {result.returncode})")
                failed.append(entry["generator"])
                continue
            if target != destination:
                shutil.copyfile(target, destination)
            print(f"{out}: {os.path.getsize(destination)} bytes", flush=True)
    if failed:
        raise Failure("failed: " + ", ".join(failed))


def main(argv):
    try:
        if len(argv) == 4 and argv[1] == "plan":
            plan(argv[2], argv[3])
        elif len(argv) == 5 and argv[1] == "run":
            run(argv[2], argv[3], argv[4])
        else:
            print(__doc__)
            return 2
    except Failure as error:
        print(f"::error title=oracle::{error}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

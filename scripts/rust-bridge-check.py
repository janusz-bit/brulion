#!/usr/bin/env python3
"""The Rust half's rules a compiler does not check (docs/RUST.md; ctest rust_bridge_rules).

  R10  no bridge function returns Result (cxx would turn an Err into a C++ exception): an
       `extern "Rust"` block of rust/crates/brulion-bridge/src/*.rs has no `Result<`;
  R11  every core crate (rust/crates/brulion-*, not the bridge nor a platform crate) forbids unsafe
       code in its lib.rs, and takes the workspace's lints.

Usage: scripts/rust-bridge-check.py [<repository root>]   (exit 1 and a line per problem)
"""
import pathlib
import re
import sys


def blocks(text, opener):
    """The bodies of the blocks that start with `opener` (an `extern "Rust"` header) up to `{`."""
    for match in re.finditer(opener, text):
        start = text.index("{", match.end() - 1)
        depth = 0
        for i in range(start, len(text)):
            if text[i] == "{":
                depth += 1
            elif text[i] == "}":
                depth -= 1
                if depth == 0:
                    yield match.start(), text[start : i + 1]
                    break


def main():
    root = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).resolve().parent.parent)
    crates = root / "rust" / "crates"
    problems = []
    for path in sorted((crates / "brulion-bridge" / "src").glob("*.rs")):
        text = path.read_text(encoding="utf-8")
        for at, body in blocks(text, r'extern\s+"Rust"\s*\{'):
            for line_no, line in enumerate(body.splitlines()):
                code = line.split("//", 1)[0]
                if re.search(r"\bResult\s*<", code):
                    line = text.count("\n", 0, at) + 1 + line_no
                    problems.append(f"{path.relative_to(root)}:{line}: a bridge function returns Result "
                                    "(R10: return a status value, rs::Status)")
    for crate in sorted(crates.glob("brulion-*")):
        name = crate.name
        if name == "brulion-bridge" or name.startswith("brulion-platform"):
            continue
        lib = crate / "src" / "lib.rs"
        if lib.exists() and "#![forbid(unsafe_code)]" not in lib.read_text(encoding="utf-8"):
            problems.append(f"{lib.relative_to(root)}: no #![forbid(unsafe_code)] (R11: a core crate)")
        manifest = crate / "Cargo.toml"
        if manifest.exists() and not re.search(r"^\[lints\]\s*\nworkspace\s*=\s*true",
                                               manifest.read_text(encoding="utf-8"), re.M):
            problems.append(f"{manifest.relative_to(root)}: takes not the workspace's lints ([lints] workspace = true)")
    for problem in problems:
        print(problem)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())

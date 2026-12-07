#!/usr/bin/env python3
"""The Rust workspace rules a compiler does not check (docs/RUST.md):

  R11  every core/app crate (rust/crates/brulion-*, not a platform crate) forbids unsafe code
       in its lib.rs, and takes the workspace's lints.

Usage: scripts/rust-bridge-check.py [<repository root>]   (exit 1 and a line per problem)
"""
import pathlib
import re
import sys


def main():
    root = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).resolve().parent.parent)
    crates = root / "rust" / "crates"
    problems = []
    for crate in sorted(crates.glob("brulion-*")):
        name = crate.name
        if name.startswith("brulion-platform"):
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

#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Unit and integration tests for scripts/recursion-audit.py.

Tests direct recursion, mutual recursion (intra-file, cross-file, impl methods, function
pointers), missing bound checks, comment/string spoofing, explicit depth/field/helper guards,
allowlist handling, stale/idle allowlist detection, Polish UTF-8 paths/comments, `#[cfg(test)]`
exclusion, and the real Brulion repository.

Usage: tests/scripts/tst_recursion_audit.py [repository root]
"""
from __future__ import annotations

import json
import pathlib
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).resolve().parents[2]).resolve()
SCRIPT = ROOT / "scripts" / "recursion-audit.py"

failed = 0


def expect(what: str, ok: object, detail: str = "") -> None:
    global failed
    if ok:
        print(f"PASS   : {what}")
    else:
        suffix = f" ({detail})" if detail else ""
        print(f"FAIL!  : {what}{suffix}")
        failed += 1


def write_file(path: pathlib.Path, content: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8")


def run_audit(
    src_dir: pathlib.Path,
    *,
    crate: str = "sample-parser",
    allowlist: pathlib.Path | None = None,
    extra_args: list[str] | None = None,
) -> tuple[int, dict[str, object], str]:
    cmd = [
        sys.executable,
        str(SCRIPT),
        "--root",
        str(src_dir.parent),
        "--scan-dir",
        f"{crate}={src_dir}",
        "--check",
        "--json",
    ]
    if allowlist is None:
        cmd.append("--no-allowlist")
    else:
        cmd.extend(["--allowlist", str(allowlist)])
    if extra_args:
        cmd.extend(extra_args)
    proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
    data = json.loads(proc.stdout) if proc.stdout.strip() else {}
    return proc.returncode, data, proc.stderr


with tempfile.TemporaryDirectory(prefix="tst_recursion_audit_") as tmp:
    base = pathlib.Path(tmp)

    # 1. Direct recursion without depth guard -> FAIL
    d1 = base / "case1_direct_unguarded" / "src"
    write_file(
        d1 / "lib.rs",
        """\
        pub fn parse_node(input: &str) -> usize {
            if input.is_empty() { return 0; }
            1 + parse_node(&input[1..])
        }
        """,
    )
    rc, data, _ = run_audit(d1)
    expect("direct unguarded recursion fails with exit code 1", rc == 1 and not data["ok"], str(data))
    expect(
        "direct unguarded recursion reports exact function id",
        len(data["unguarded"]) == 1
        and data["unguarded"][0]["members"] == ["sample-parser::lib::parse_node"],
        str(data["unguarded"]),
    )

    # 2. Mutual recursion A -> B -> A without depth guard -> FAIL
    d2 = base / "case2_mutual_unguarded" / "src"
    write_file(
        d2 / "expr.rs",
        """\
        fn parse_expr(s: &str) -> usize {
            parse_atom(s)
        }
        fn parse_atom(s: &str) -> usize {
            if s.starts_with('(') { parse_expr(&s[1..]) } else { 1 }
        }
        """,
    )
    rc, data, _ = run_audit(d2)
    expect("mutual unguarded recursion A->B->A fails", rc == 1 and not data["ok"], str(data))
    expect(
        "mutual unguarded recursion groups both functions in one SCC",
        len(data["unguarded"]) == 1
        and data["unguarded"][0]["members"]
        == ["sample-parser::expr::parse_atom", "sample-parser::expr::parse_expr"],
        str(data["unguarded"]),
    )

    # 3. Cross-file mutual recursion + impl method fn-pointer cycle without guard -> FAIL
    d3 = base / "case3_cross_file_and_fnptr" / "src"
    write_file(
        d3 / "alpha.rs",
        """\
        pub fn entry(s: &str) -> usize { beta::step(s) }
        pub struct P;
        impl P {
            fn loop_with(&mut self, f: fn(&mut Self)) { f(self); }
            fn a(&mut self) { self.loop_with(Self::b); }
            fn b(&mut self) { self.a(); }
        }
        """,
    )
    write_file(
        d3 / "beta.rs",
        """\
        pub fn step(s: &str) -> usize { alpha::entry(s) }
        """,
    )
    rc, data, _ = run_audit(d3)
    expect("cross-file mutual recursion and Self::fnptr cycle both fail", rc == 1 and len(data["unguarded"]) == 2, str(data))

    # 4. Passing `depth + 1` WITHOUT checking a bound -> FAIL
    d4 = base / "case4_unchecked_depth" / "src"
    write_file(
        d4 / "broken.rs",
        """\
        pub fn walk(s: &str, depth: usize) -> usize {
            // depth > MAX_DEPTH (comment must not count!)
            let _fake = "if depth > MAX_DEPTH { return 0; }";
            if s.is_empty() { return 0; }
            walk(&s[1..], depth + 1)
        }
        """,
    )
    rc, data, _ = run_audit(d4)
    expect("unchecked depth parameter with spoofed comment/string still fails", rc == 1 and not data["ok"], str(data))

    # 5. Direct recursion with explicit depth parameter guard -> PASS
    d5 = base / "case5_guarded_param" / "src"
    write_file(
        d5 / "safe.rs",
        """\
        const MAX_DEPTH: usize = 64;
        pub fn parse_safe(s: &str, depth: usize) -> Option<usize> {
            if depth > MAX_DEPTH { return None; }
            if s.is_empty() { return Some(0); }
            parse_safe(&s[1..], depth + 1)
        }
        """,
    )
    rc, data, _ = run_audit(d5)
    expect("direct recursion with explicit depth bound check passes", rc == 0 and data["ok"], str(data))
    expect(
        "guarded SCC is recorded with status=guarded",
        len(data["sccs"]) == 1 and data["sccs"][0]["status"] == "guarded",
        str(data["sccs"]),
    )

    # 6. Mutual recursion with 1-hop guard helper (`self.enter()`) -> PASS
    d6 = base / "case6_guarded_helper" / "src"
    write_file(
        d6 / "parser.rs",
        """\
        const MAX_NESTING: usize = 64;
        struct Parser { nesting: usize }
        impl Parser {
            fn enter(&mut self) -> Result<(), ()> {
                self.nesting += 1;
                if self.nesting > MAX_NESTING { return Err(()); }
                Ok(())
            }
            fn expr(&mut self) -> Result<(), ()> {
                self.enter()?;
                self.group()
            }
            fn group(&mut self) -> Result<(), ()> {
                self.expr()
            }
        }
        """,
    )
    rc, data, _ = run_audit(d6)
    expect("mutual recursion guarded via 1-hop `self.enter()` helper passes", rc == 0 and data["ok"], str(data))

    # 7. Allowlisted unguarded recursion -> PASS, partial allowlist -> FAIL
    d7 = base / "case7_allowlist" / "src"
    write_file(
        d7 / "ser.rs",
        """\
        fn emit_map(n: usize) { if n > 0 { emit_list(n - 1); } }
        fn emit_list(n: usize) { if n > 0 { emit_map(n - 1); } }
        """,
    )
    allow_full = base / "case7_allowlist" / "allow.txt"
    write_file(
        allow_full,
        """\
        # Audited serializer entries
        sample-parser::ser::emit_map | Bounded by parser MAX_DEPTH (32).
        sample-parser::ser::emit_list | Bounded by parser MAX_DEPTH (32).
        """,
    )
    rc, data, _ = run_audit(d7, allowlist=allow_full)
    expect("allowlisted mutual recursion passes when every member is listed", rc == 0 and data["ok"], str(data))

    allow_partial = base / "case7_allowlist" / "allow_partial.txt"
    write_file(
        allow_partial,
        "sample-parser::ser::emit_map | Only one member listed.\n",
    )
    rc, data, _ = run_audit(d7, allowlist=allow_partial)
    expect("partial allowlist on mutual recursion fails", rc == 1 and not data["ok"], str(data))

    # 8. Stale / idle allowlist entries -> FAIL (missing fn, non-recursive fn, already-guarded fn)
    d8 = base / "case8_stale_allowlist" / "src"
    write_file(
        d8 / "clean.rs",
        """\
        const MAX_DEPTH: usize = 32;
        pub fn flat(x: usize) -> usize { x + 1 }
        pub fn guarded(x: usize, depth: usize) -> usize {
            if depth >= MAX_DEPTH { return x; }
            guarded(x, depth + 1)
        }
        """,
    )
    allow_missing = base / "case8_stale_allowlist" / "stale_missing.txt"
    write_file(allow_missing, "sample-parser::clean::removed_fn | Old entry.\n")
    rc, data, _ = run_audit(d8, allowlist=allow_missing)
    expect("stale allowlist entry for deleted function fails", rc == 1 and len(data["stale_allowlist"]) == 1, str(data))

    allow_nonrec = base / "case8_stale_allowlist" / "stale_nonrec.txt"
    write_file(allow_nonrec, "sample-parser::clean::flat | No longer recursive.\n")
    rc, data, _ = run_audit(d8, allowlist=allow_nonrec)
    expect("stale allowlist entry for non-recursive function fails", rc == 1 and len(data["stale_allowlist"]) == 1, str(data))

    allow_already_guarded = base / "case8_stale_allowlist" / "stale_guarded.txt"
    write_file(allow_already_guarded, "sample-parser::clean::guarded | Now has depth guard.\n")
    rc, data, _ = run_audit(d8, allowlist=allow_already_guarded)
    expect(
        "stale allowlist entry for already-guarded function fails",
        rc == 1 and len(data["stale_allowlist"]) == 1,
        str(data),
    )

    # 9. Malformed allowlist entry (missing reason) -> FAIL
    allow_bad = base / "case8_stale_allowlist" / "bad.txt"
    write_file(allow_bad, "sample-parser::clean::flat |\n")
    rc, data, _ = run_audit(d8, allowlist=allow_bad)
    expect("malformed allowlist entry with empty reason fails", rc == 1 and len(data["allowlist_errors"]) == 1, str(data))

    # 10. Comments, nested block comments, raw strings, lifetimes, Polish diacritics, wrapper
    #     delegation, and #[cfg(test)] unguarded recursion do NOT trigger false positives -> PASS
    d10 = base / "case10_hygiene" / "src"
    write_file(
        d10 / "zażółć.rs",
        '''\
        /* outer /* nested comment calling not_recursive() */ still comment */
        pub struct Inner;
        impl Inner { pub fn process(&self) {} }
        pub struct Wrapper { inner: Inner }
        impl Wrapper {
            pub fn process<'a>(&'a self, tekst: &'a str) -> &'a str {
                let _raw = r#"process(tekst); /* zażółć gęślą jaźń ąćęłńóśźż */"#;
                let _ch = '\\'';
                self.inner.process();
                tekst
            }
        }
        #[cfg(test)]
        mod tests {
            fn unguarded_test_helper(n: usize) -> usize {
                if n == 0 { 0 } else { unguarded_test_helper(n - 1) }
            }
        }
        ''',
    )
    rc, data, _ = run_audit(d10)
    expect(
        "nested comments, raw strings, Polish UTF-8, wrapper delegation, and #[cfg(test)] produce zero false positives",
        rc == 0 and data["ok"] and len(data["sccs"]) == 0,
        str(data),
    )

# 11. Real repository check -> PASS
real_proc = subprocess.run(
    [sys.executable, str(SCRIPT), "--root", str(ROOT), "--check", "--json"],
    capture_output=True,
    text=True,
    check=False,
)
real_data = json.loads(real_proc.stdout) if real_proc.stdout.strip() else {}
expect(
    "real repository passes scripts/recursion-audit.py --check",
    real_proc.returncode == 0
    and real_data.get("ok") is True
    and real_data.get("unguarded") == []
    and real_data.get("stale_allowlist") == []
    and real_data.get("allowlist_errors") == [],
    f"rc={real_proc.returncode}, stderr={real_proc.stderr!r}, data={real_data}",
)
expect(
    "real repository scans >1000 parser functions and verifies guarded SCCs",
    int(real_data.get("functions_scanned", 0)) > 1000
    and sum(1 for s in real_data.get("sccs", []) if s["status"] == "guarded") >= 15,
    f"scanned={real_data.get('functions_scanned')}",
)

print()
print(f"tst_recursion_audit: {'FAILED, ' + str(failed) + ' failure(s)' if failed else 'all passed'}")
sys.exit(1 if failed else 0)

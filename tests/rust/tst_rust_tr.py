#!/usr/bin/env python3
"""scripts/rust-tr.py on a crate and catalogs of its own (ctest rust_tr_script): the tr! texts it
finds (plain, with a disambiguation, escapes, over lines; not in tests, not in brulion-tr), the C++
it writes for lupdate, the messages it adds to a catalog (into an existing context and a new one,
never twice), and --check before and after."""
import pathlib
import subprocess
import sys
import tempfile

script = sys.argv[1]
failures = []


def check(condition, what):
    if not condition:
        failures.append(what)


def run(root, *args):
    return subprocess.run([sys.executable, script, *args, str(root)], capture_output=True, text=True)


CATALOG = """<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE TS>
<TS version="2.1" language="pl_PL">
<context>
    <name>brulion::sync</name>
    <message>
        <location filename="../src/core/sync/engine.cpp" line="10"/>
        <source>Sync</source>
        <translation>Synchronizacja</translation>
    </message>
</context>
</TS>
"""

with tempfile.TemporaryDirectory() as tmp:
    root = pathlib.Path(tmp)
    (root / "rust/crates/brulion-demo/src/deep").mkdir(parents=True)
    (root / "rust/crates/brulion-tr/src").mkdir(parents=True)
    (root / "src/core/bridge").mkdir(parents=True)
    (root / "i18n").mkdir()
    (root / "rust/crates/brulion-demo/src/lib.rs").write_text(
        'pub fn a() -> String { tr!("brulion::sync", "Sync") }\n'
        'pub fn b() -> String {\n    tr!(\n        "brulion::sync",\n        "Moved %1 to \\"%2\\"",\n        x, y\n    )\n}\n'
        'pub fn c() -> String { tr!("brulion::ui", "Normal", disambiguation = "text width") }\n'
        'pub fn d() -> String { tr!("brulion::ui", "Line\\none & <two> \\u{17c}") }\n'
        'pub fn e() -> String { tr!("brulion::ui", "Long \\\n     text") }\n'
        '#[cfg(test)]\nmod tests { fn t() { tr!("brulion::test", "Only in a test"); } }\n',
        encoding="utf-8")
    (root / "rust/crates/brulion-demo/src/deep/more.rs").write_text(
        'fn f() -> String { tr!("brulion::sync", "Sync") }\n', encoding="utf-8")
    (root / "rust/crates/brulion-tr/src/lib.rs").write_text(
        '//! let t = tr!("brulion::doc", "Example");\n', encoding="utf-8")
    (root / "i18n/brulion_pl.ts").write_text(CATALOG, encoding="utf-8")
    (root / "i18n/brulion_de.ts").write_text(CATALOG.replace("pl_PL", "de_DE").replace("Synchronizacja", "Sync"),
                                             encoding="utf-8")

    first = run(root, "--check")
    check(first.returncode == 1, f"--check before: {first.returncode} {first.stdout}")
    done = run(root)
    check(done.returncode == 0, f"update: {done.returncode} {done.stdout} {done.stderr}")
    cpp = (root / "src/core/bridge/trtexts.cpp").read_text(encoding="utf-8")
    check('QT_TRANSLATE_NOOP("brulion::sync", "Sync"),' in cpp, cpp)
    check(cpp.count('"Sync"') == 1, "a text found twice is written once")
    check('QT_TRANSLATE_NOOP("brulion::sync", "Moved %1 to \\"%2\\""),' in cpp, cpp)
    check('QT_TRANSLATE_NOOP3("brulion::ui", "Normal", "text width"),' in cpp, cpp)
    check('"Line\\none & <two> ż"' in cpp, cpp)
    check('"Long text"' in cpp, "a continued line")
    check("Only in a test" not in cpp and "Example" not in cpp, "tests and brulion-tr left out")
    check("//: rust/crates/brulion-demo/src/lib.rs:1" in cpp, "the origin for translators")
    pl = (root / "i18n/brulion_pl.ts").read_text(encoding="utf-8")
    check(pl.count("<source>Sync</source>") == 1, "an existing message is not added again")
    check("<translation>Synchronizacja</translation>" in pl, "translations kept")
    check("<source>Moved %1 to &quot;%2&quot;</source>" in pl, pl)
    check("<source>Line\none &amp; &lt;two&gt; ż</source>" in pl, pl)
    check("<comment>text width</comment>" in pl, pl)
    check(pl.count("<name>brulion::ui</name>") == 1 and pl.index("<name>brulion::ui</name>") < pl.index("</TS>"),
          "a new context")
    sync = pl[pl.index("<name>brulion::sync</name>"):pl.index("</context>")]
    check("Moved %1" in sync, "added into its existing context")
    check('<translation type="unfinished"></translation>' in pl, "unfinished")
    check('<location filename="../src/core/bridge/trtexts.cpp" line="' in pl, "located in trtexts.cpp")
    check("<extracomment>rust/crates/brulion-demo/src/lib.rs:3</extracomment>" in pl, pl)
    de = (root / "i18n/brulion_de.ts").read_text(encoding="utf-8")
    check("Moved %1" in de, "German too")
    again = run(root, "--check")
    check(again.returncode == 0, f"--check after: {again.returncode} {again.stdout}")
    check(run(root).stdout == "", "a second run changes nothing")
    (root / "rust/crates/brulion-demo/src/lib.rs").write_text(
        'fn z() -> String { tr!("brulion::sync", "Nowy") }\n', encoding="utf-8")
    stale = run(root, "--check")
    check(stale.returncode == 1 and "trtexts.cpp" in stale.stdout, f"a new text: {stale.stdout}")

for failure in failures:
    print("FAIL:", failure)
sys.exit(1 if failures else 0)

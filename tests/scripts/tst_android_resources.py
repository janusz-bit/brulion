#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Tests the string resources of the brulion-android plugin (alarms, notifications, widgets,
Quick Settings tiles, launcher shortcuts).

English is Brulion's main language (docs/DECISIONS.md, "English first"), so Android's default
resources — what a phone set to French, Spanish or Japanese sees — must be English. Polish and
German are translations in their own qualified folders. Checked here, for strings.xml and
widget_strings.xml of res/values (English), res/values-pl and res/values-de:

  * every file exists and parses, and holds only unique, non-empty <string> entries;
  * the three languages have exactly the same keys (no missing translation, no orphan);
  * every translation has the same format placeholders (%1$s, %1$d, …) as the English string;
  * apostrophes are escaped (aapt rejects a bare ' in a string);
  * the default folder is English: no Polish letters (ąćęłńóśźż), and no string equal to its
    Polish translation unless it is language-neutral (the app's name, "Alarm");
  * the Polish translation keeps its Polish letters, and the German one its German ones;
  * there is no res/values-en copy left to drift from the English default;
  * every R.string.* / @string/* the plugin's code, manifest and layouts use exists;
  * the checker itself, on broken fixtures (a Polish default, a missing key, a placeholder that
    differs, a bare apostrophe, a leftover values-en).

Usage: tests/scripts/tst_android_resources.py [repository root]
"""

import pathlib
import re
import sys
import tempfile
import xml.etree.ElementTree as ET

ROOT = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).resolve().parents[2]).resolve()
PLUGIN = ROOT / "src-tauri" / "plugins" / "brulion-android" / "android" / "src" / "main"

FILES = ("strings.xml", "widget_strings.xml")
DEFAULT = "values"
TRANSLATIONS = ("values-pl", "values-de")
POLISH_LETTERS = set("ąćęłńóśźżĄĆĘŁŃÓŚŹŻ")
GERMAN_LETTERS = set("äöüßÄÖÜ")
# Strings that read the same in English and Polish.
LANGUAGE_NEUTRAL = {"Brulion", "Alarm", "Alarm · %1$s"}
PLACEHOLDER = re.compile(r"%(?:\d+\$)?[-#+ 0,(]*\d*(?:\.\d+)?[a-zA-Z%]")

failed = 0
quiet = False


def expect(what: str, ok: object) -> None:
    global failed
    if not ok:
        failed += 1
    if not quiet:
        print(f"{'PASS   ' if ok else 'FAIL!  '}: {what}")


def load(path: pathlib.Path) -> "tuple[dict[str, str], list[str]]":
    """The file's strings by name, and what is wrong with it (empty when nothing is)."""
    problems: "list[str]" = []
    if not path.is_file():
        return {}, [f"{path.name} is missing"]
    try:
        root = ET.parse(path).getroot()
    except ET.ParseError as e:
        return {}, [f"does not parse: {e}"]
    strings: "dict[str, str]" = {}
    for el in root.iter("string"):
        name = el.get("name") or ""
        text = "".join(el.itertext())
        if not name:
            problems.append("a <string> without a name")
        elif name in strings:
            problems.append(f"{name} is defined twice")
        if not text.strip():
            problems.append(f"{name} is empty")
        strings[name] = text
    return strings, problems


def placeholders(text: str) -> "list[str]":
    return sorted(m for m in PLACEHOLDER.findall(text) if m != "%%")


def bare_apostrophes(strings: "dict[str, str]") -> "list[str]":
    out = []
    for name, text in strings.items():
        quoted = len(text) >= 2 and text.startswith('"') and text.endswith('"')
        if not quoted and re.search(r"(?<!\\)'", text):
            out.append(name)
    return out


def check_resources(main: pathlib.Path, label: str) -> int:
    """Runs every resource check on the plugin's src/main at [main]; returns the failure count."""
    global failed
    before = failed
    res = main / "res"
    for file in FILES:
        default, problems = load(res / DEFAULT / file)
        expect(f"{label}: {DEFAULT}/{file} parses with unique, non-empty strings" + (f" — {problems}" if problems else ""),
               not problems and default)
        polish_in_default = sorted(n for n, t in default.items() if POLISH_LETTERS & set(t))
        expect(f"{label}: {DEFAULT}/{file} (the default) has no Polish letters"
               + (f" — {polish_in_default}" if polish_in_default else ""), not polish_in_default)
        bare = bare_apostrophes(default)
        expect(f"{label}: {DEFAULT}/{file} escapes its apostrophes" + (f" — {bare}" if bare else ""), not bare)

        for folder in TRANSLATIONS:
            strings, problems = load(res / folder / file)
            expect(f"{label}: {folder}/{file} parses with unique, non-empty strings" + (f" — {problems}" if problems else ""),
                   not problems and strings)
            missing = sorted(set(default) - set(strings))
            orphans = sorted(set(strings) - set(default))
            expect(f"{label}: {folder}/{file} translates every key of {DEFAULT}/{file}"
                   + (f" — misses {missing}" if missing else ""), not missing)
            expect(f"{label}: {folder}/{file} has no key {DEFAULT}/{file} lacks"
                   + (f" — {orphans}" if orphans else ""), not orphans)
            differing = sorted(n for n in set(default) & set(strings) if placeholders(default[n]) != placeholders(strings[n]))
            expect(f"{label}: {folder}/{file} has the placeholders of {DEFAULT}/{file}"
                   + (f" — {differing}" if differing else ""), not differing)
            bare = bare_apostrophes(strings)
            expect(f"{label}: {folder}/{file} escapes its apostrophes" + (f" — {bare}" if bare else ""), not bare)
            if folder == "values-pl":
                same = sorted(n for n in set(default) & set(strings)
                              if default[n] == strings[n] and default[n] not in LANGUAGE_NEUTRAL)
                expect(f"{label}: {DEFAULT}/{file} is not the Polish text" + (f" — same as Polish: {same}" if same else ""),
                       not same)
                expect(f"{label}: {folder}/{file} is Polish (has Polish letters)",
                       any(POLISH_LETTERS & set(t) for t in strings.values()))
            if folder == "values-de":
                expect(f"{label}: {folder}/{file} is German (has German letters)",
                       any(GERMAN_LETTERS & set(t) for t in strings.values()))

    leftover = sorted(str(p.relative_to(res)) for p in (res / "values-en").glob("*.xml")) if (res / "values-en").is_dir() else []
    expect(f"{label}: no values-en copy of the English default" + (f" — {leftover}" if leftover else ""), not leftover)

    defined: "set[str]" = set()
    for file in FILES:
        defined |= set(load(res / DEFAULT / file)[0])
    used: "dict[str, str]" = {}
    for path in sorted(main.rglob("*")):
        if path.suffix not in (".kt", ".java", ".xml") or not path.is_file():
            continue
        text = path.read_text(encoding="utf-8")
        for name in re.findall(r"(?<![\w.])R\.string\.(\w+)", text) + re.findall(r"@string/(\w+)", text):
            used.setdefault(name, str(path.relative_to(main)))
    undefined = sorted(f"{n} ({where})" for n, where in used.items() if n not in defined)
    expect(f"{label}: every string the code, manifest and layouts use is defined"
           + (f" — {undefined}" if undefined else ""), not undefined)
    return failed - before


# --- the repository ----------------------------------------------------------------------------------
check_resources(PLUGIN, "plugin")


# --- the checker, on its own cases -------------------------------------------------------------------
def fixture(files: "dict[str, str]") -> "tuple[tempfile.TemporaryDirectory, pathlib.Path]":
    tmp = tempfile.TemporaryDirectory()
    main = pathlib.Path(tmp.name) / "main"
    for rel, body in files.items():
        path = main / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(body, encoding="utf-8")
    return tmp, main


def xml(**strings: str) -> str:
    rows = "".join(f'  <string name="{k}">{v}</string>\n' for k, v in strings.items())
    return f'<?xml version="1.0" encoding="utf-8"?>\n<resources>\n{rows}</resources>\n'


GOOD = {
    "res/values/strings.xml": xml(a="Snooze %1$s", b="Today\\'s journal", c="Brulion"),
    "res/values-pl/strings.xml": xml(a="Drzemka %1$s", b="Dziennik na dziś", c="Brulion"),
    "res/values-de/strings.xml": xml(a="Schlummern %1$s", b="Journal für heute", c="Brulion"),
    "res/values/widget_strings.xml": xml(w="Tomorrow"),
    "res/values-pl/widget_strings.xml": xml(w="Jutro żółw"),
    "res/values-de/widget_strings.xml": xml(w="Übermorgen"),
    "java/X.kt": "val s = R.string.a + android.R.string.cancel\n",
    "AndroidManifest.xml": '<application android:label="@string/c"/>\n',
}


def self_test(what: str, files: "dict[str, str]", should_fail: bool) -> None:
    global failed, quiet
    tmp, main = fixture(files)
    with tmp:
        saved = failed
        quiet = True
        found = check_resources(main, "fixture")
        quiet = False
        failed = saved
    expect(f"self-test: {what} {'fails' if should_fail else 'passes'}", (found > 0) == should_fail)


print()
self_test("well-formed English/Polish/German resources", GOOD, False)
self_test("a Polish default without Polish letters (the old layout)",
          {**GOOD, "res/values/strings.xml": xml(a="Snooze %1$s", b="Dziennik na dziś", c="Brulion")}, True)
self_test("Polish letters in the default", {**GOOD, "res/values/widget_strings.xml": xml(w="Dziś")}, True)
self_test("a key missing in German", {**GOOD, "res/values-de/strings.xml": xml(a="Schlummern %1$s", c="Brulion")}, True)
self_test("an orphan Polish key", {**GOOD, "res/values-pl/widget_strings.xml": xml(w="Jutro żółw", x="Łódź")}, True)
self_test("a placeholder that differs (%1$d for %1$s)",
          {**GOOD, "res/values-pl/strings.xml": xml(a="Drzemka %1$d", b="Dziennik na dziś", c="Brulion")}, True)
self_test("a bare apostrophe", {**GOOD, "res/values/strings.xml": xml(a="Snooze %1$s", b="Today's journal", c="Brulion")}, True)
self_test("a leftover values-en", {**GOOD, "res/values-en/strings.xml": xml(a="Snooze %1$s")}, True)
self_test("a missing values-pl file", {k: v for k, v in GOOD.items() if k != "res/values-pl/widget_strings.xml"}, True)
self_test("malformed XML", {**GOOD, "res/values-de/strings.xml": "<resources><string name='a'>x</resources>"}, True)
self_test("a string the code uses but nobody defines", {**GOOD, "java/X.kt": "val s = R.string.nowhere\n"}, True)

print()
print(f"tst_android_resources: {'FAILED, ' + str(failed) + ' failure(s)' if failed else 'all passed'}")
sys.exit(1 if failed else 0)

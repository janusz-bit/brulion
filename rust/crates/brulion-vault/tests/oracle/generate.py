#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt.gz: inputs of the vault module's pure parts and what the C++ made of them.

    python3 -I tests/oracle/generate.py <the built oracle> [<dump folder>]

The oracle is `oracle.cpp` here linked with the C++ module (see its header), run with TZ=UTC.
Each line of the fixture: the mode, a tab, the input as hex, a tab, the SHA-256 of the answer
(the format `oracle.cpp` and `tests/qt_oracle.rs` share). With a dump folder the answers are
also written there (`NNNNN.txt`).

The corpus (seeded): config.json files — every key with valid values, wrong types and edge cases,
unknown keys, the "flashcards" object, broken and truncated documents —, files written over others,
moment.js formats, Qt date formats, Obsidian's settings files with tracked files and bases, settings
notes (YAML forms, CRLF, a BOM, malformed), their merges, migrations and single-key edits, dictionaries,
flashcard values as QML and the command line give them, and vault paths.
"""
import gzip
import hashlib
import io
import json
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_oracle.txt.gz")
rng = random.Random(20261204)
F = b"\x1f"
G = "\x1d"

# ---- values -------------------------------------------------------------------------------------

FOLDERS = ["Dziennik", "journals", "Journals", "./a//b/", "/x/../y", "a\\b", "", "  ", "Żółw/ąę", "a\u0301",
           ".trash/x", "../../x", "/", ".", "Projekty/Dom 2026", "🦕/ż", "templates", "assets", "Szablony",
           "Załączniki", "x/", " Dziennik ", "ﬁ", "\u212a"]
FILES = ["templates/journal.md", "Szablony/Dzień.md", "Szablony/Dzień", "t.MD", "../t.md", "", "a\\b.md",
         "templates/weekly.md", "templates/monthly.md", "żółw.markdown", "x.txt"]
FORMATS = ["yyyy-MM-dd", " dd.MM.yyyy ", "yyyy", "MM-dd", "'x'", "", "dddd d MMMM yyyy", "yy-M-d",
           "yyyy/MM/dd", "yyyy-MM-dd'T'", "d.M.yy", "MMM d, yyyy", "yyyy_MM_dd", "dd.MM", "ddd yyyy-MM-dd",
           "yyyyMMdd", "'Dzień' yyyy-MM-dd", "yyyy-MM-dd HH:mm", "  ", "yyyy-ww", "yyyy-MM-dd''", "\tyyyy-MM-dd\n",
           "yyyy-MM-ddd", "MMMM", "y-M-d", "yyyyy-MM-dd"]
WEEK_FORMATS = ["yyyy-'W'ww", "'Tydzień' ww yyyy", "ww", "yyyy-MM", "", "yyyy 'W'w", " yyyy-'W'ww ",
                "yyyy/'W'ww", "'W'ww-yyyy", "yy-'W'ww", "yyyy-ww-dd", "x"]
MONTH_FORMATS = ["yyyy-MM", "MM.yyyy", "yyyy-MM-dd", "MMMM yyyy", "yyyy", "MMM yyyy", " yyyy/MM ", "M-yy",
                 "'Miesiąc' MM yyyy", "MM", "yyyy-MMM"]
TIMES = ["9:00", "09:00", "24:00", "7:5", "07:05 ", "\t08:30", "8:30\n", "１２:00", "23:59", "00:00", "0:00",
         "12:60", "9", "09:00:00", " 9:00", "123:00", "-1:00", "+9:00", "9:0", "09.00"]
MODES = ["outline", "Document", " OUTLINE ", "kanban", "", "document\n", "dokument", "Outline\t", "ꝏutline"]
WEEKS = [0, 1, 2, 3, 4, 5, 6, 7, 8, -1, 1.5, "1", None, 7.0, 3.0000000001, 1e0, 100, True]
THEMES = ["Motywy/Sepia ciepła.md", "", "a.png", ".obsidian/t.md", "../x.md", "./Motywy//Żółty.md", "M.MD",
          ".trash/m.md", "x.markdown", "~syncthing~a.md.tmp"]
WRONG = [None, True, False, 5, -2.5, [], [1, "a"], {}, {"a": 1}, "", "żółw", 1e300]


def pick_wrong():
    return rng.choice(WRONG)


def of(pool, wrong=0.2):
    return pick_wrong() if rng.random() < wrong else rng.choice(pool)


TAGS = ["#Fiszki", " flashcards/Język ", "fiszki", "a b", "#", "  ", "#Żółw", "żółw", "ŁÓDŹ", "x\ty", "##double",
        "🦕", "\u212a", "tag,other"]
SEPS = ["::", ":::", "?", "??", " → ", "", " ?? ", "a\nb", "a\rb", "x" * 40, "x" * 41, "🦕" * 20, "🦕" * 21,
        " --- ", "---", "\t", "ż" * 40]
PATTERNS = ["<<[123;;]answer[;;hint]>>", "|[123;;]answer[;;hint]|", "  ", "", "a\nb", "{{x}}", " x "]


def weights():
    base = [0.212, 1.2931, 2.3065, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796, 1.4835, 0.0614,
            0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.2]
    r = rng.random()
    if r < 0.2:
        return []
    if r < 0.3:
        return base[:20]
    if r < 0.4:
        return base[:20] + ["dużo"]
    if r < 0.5:
        return "0.2"
    w = [x * rng.choice([1, 1, 1, 0.01, 100, -1, 1e300, 0]) for x in base]
    if rng.random() < 0.3:
        w[rng.randrange(21)] = rng.choice([500, -5, 1e-9, 1e20, 3])
    return w


def flashcard_value(key):
    if rng.random() < 0.15:
        return pick_wrong()
    if key in ("tags", "reviewTags", "tagsToIgnore", "noteTagsToIgnore"):
        if rng.random() < 0.5:
            return ", ".join(rng.choice(TAGS) for _ in range(rng.randint(0, 3)))
        return [rng.choice(TAGS) for _ in range(rng.randint(0, 4))]
    if key in ("singleLineSeparator", "singleLineReversedSeparator", "multilineSeparator",
               "multilineReversedSeparator", "multilineEndMarker"):
        return rng.choice(SEPS)
    if key in ("clozeHighlights", "clozeBold", "clozeCurly", "foldersAsDecks", "loadBalance", "clozesAsInputs",
               "openRandomNote"):
        return rng.choice([True, False, "true", 1])
    if key == "baseEase":
        return rng.choice([130, 129, 250, 250.5, 1000, 1001, 300, "dużo", 130.0])
    if key == "easyBonus":
        return rng.choice([1, 5, 0.9, 5.1, 1.3, 1.5, 2.25])
    if key == "lapsesIntervalChange":
        return rng.choice([0.1, 1, 1.1, 0.5, 0.8, 0.09999999999999999, 0.30000000000000004])
    if key == "maxNoteInterval":
        return rng.choice([1, 0, 36525, 36526, 365, 10.5])
    if key == "fsrsWeights":
        return weights()
    if key == "foldersToIgnore":
        if rng.random() < 0.5:
            return ", ".join(rng.choice(FOLDERS + ["**/*.excalidraw.md", "Kursy/*/*.md"]) for _ in range(3))
        return [rng.choice(FOLDERS + ["**/*.excalidraw.md"]) for _ in range(rng.randint(0, 3))]
    if key == "clozePatterns":
        if rng.random() < 0.5:
            return "\n".join(rng.choice(PATTERNS) for _ in range(3))
        return [rng.choice(PATTERNS) for _ in range(rng.randint(0, 3))]
    return rng.choice(["żółw", 1, [1, 2], {"a": True}])


FC_KEYS = ["tags", "reviewTags", "tagsToIgnore", "noteTagsToIgnore", "singleLineSeparator",
           "singleLineReversedSeparator", "multilineSeparator", "multilineReversedSeparator", "multilineEndMarker",
           "clozeHighlights", "clozeBold", "clozeCurly", "foldersAsDecks", "loadBalance", "clozesAsInputs",
           "openRandomNote", "baseEase", "easyBonus", "lapsesIntervalChange", "maxNoteInterval", "fsrsWeights",
           "foldersToIgnore", "clozePatterns", "przyszłość", "typeAnswer"]


def flashcards():
    if rng.random() < 0.08:
        return pick_wrong()
    return {k: flashcard_value(k) for k in rng.sample(FC_KEYS, rng.randint(0, 6))}


KEYS = {
    "version": lambda: rng.choice([1, 2, 1.0, "1", None, 0.9999999999999999, 1.0000000000000002]),
    "journalsFolder": lambda: of(FOLDERS),
    "journalFileFormat": lambda: of(FORMATS),
    "newPagesFolder": lambda: of(FOLDERS),
    "attachmentsFolder": lambda: of(FOLDERS),
    "templatesFolder": lambda: of(FOLDERS),
    "journalTemplate": lambda: of(FILES),
    "defaultReminderTime": lambda: of(TIMES),
    "weekStartsOn": lambda: rng.choice(WEEKS),
    "journalMode": lambda: of(MODES),
    "pageMode": lambda: of(MODES),
    "weeklyFolder": lambda: of(FOLDERS),
    "weeklyFileFormat": lambda: of(WEEK_FORMATS),
    "weeklyTemplate": lambda: of(FILES),
    "monthlyFolder": lambda: of(FOLDERS),
    "monthlyFileFormat": lambda: of(MONTH_FORMATS),
    "monthlyTemplate": lambda: of(FILES),
    "flashcards": flashcards,
    "themePage": lambda: of(THEMES),
    "przyszłość": lambda: rng.choice(["żółw", {"on": True}, [1, 2], None]),
    "pluginX": lambda: {"on": rng.choice([True, False]), "żółw": [1, 2.5, "x"]},
    "\U0001f995": lambda: 1,
    "\ue000": lambda: 2,
}


def config_object():
    return {k: KEYS[k]() for k in rng.sample(list(KEYS), rng.randint(0, 10))}


def dumps(obj):
    text = json.dumps(obj, ensure_ascii=rng.random() < 0.2, indent=rng.choice([None, None, 2, 4]))
    return text.encode()


def broken(doc):
    r = rng.random()
    if r < 0.4 and len(doc) > 1:
        return doc[: rng.randrange(len(doc))]
    if r < 0.7:
        i = rng.randrange(len(doc) + 1)
        return doc[:i] + rng.choice([b",", b"}", b"]", b":", b"x", b"\"", b"\\", b"\xff", b"\xc5", b"{", b"[",
                                     b" ", b"\x00", b"1e400", b"-"]) + doc[i:]
    if r < 0.85:
        i = rng.randrange(len(doc))
        return doc[:i] + doc[i + 1:]
    return rng.choice([b"", b" ", b"[1, 2]", b"\"journals\"", b"1", b"null", b"true", b"{} x", b"{}{}",
                       b"{\"a\":}", b"[" * 1100, b"{\"a\":" * 1030, b"\xef\xbb\xbf", b"\xef\xbb\xbf\xef\xbb\xbf{}",
                       b"{\"a\":1,}", b"{\"a\" 1}", b"{'a':1}", b"{\"\\u00\":1}", b"{\"a\":01}", b"{\"a\":.5}",
                       b"{\"a\":1.}", b"{\"a\":-}", b"{\"a\":\"\\ud800\"}", b"{\"a\":\"\x01\"}"])


def config_bytes():
    doc = dumps(config_object())
    r = rng.random()
    if r < 0.12:
        return broken(doc)
    if r < 0.17:
        return b"\xef\xbb\xbf" + doc
    if r < 0.2:  # a key twice: the last wins
        return doc[:1] + b"\"journalsFolder\": \"Pierwszy\", " + doc[1:] if len(doc) > 2 else doc
    return doc


TEST_CONFIGS = [
    b"{}", b"{\"version\":1,\"journalsFolder\":\"Dziennik\",\"weekStartsOn\":0,\"defaultReminderTime\":\"8:30\",\"future\":{\"on\":true}}",
    "{\"version\": 1, \"journalsFolder\": \"journals\", \"journalFileFormat\": \"yyyy-MM-dd\", \"newPagesFolder\": \"\", "
    "\"attachmentsFolder\": \"assets\", \"templatesFolder\": \"templates\", \"journalTemplate\": \"templates/journal.md\", "
    "\"defaultReminderTime\": \"09:00\", \"weekStartsOn\": 1, \"journalMode\": \"outline\", \"pageMode\": \"document\"}".encode(),
    b"{ to nie jest JSON", b"[1, 2]", b"\"journals\"", b"",
    b"{\"journalsFolder\": 5}", b"{\"journalFileFormat\": \"yyyy-MM\"}", b"{\"journalFileFormat\": \"  \"}",
    b"{\"defaultReminderTime\": \"24:00\"}", b"{\"defaultReminderTime\": \"9\"}", b"{\"defaultReminderTime\": 900}",
    b"{\"weekStartsOn\": 8}", b"{\"weekStartsOn\": 1.5}", b"{\"weekStartsOn\": \"1\"}", b"{\"version\": 2}",
    b"{\"journalTemplate\": null}", b"{\"journalMode\": \"kanban\"}", b"{\"journalMode\": \"\"}",
    b"{\"pageMode\": 1}", b"{\"pageMode\": true}", b"{\"pageMode\": \"dokument\"}", b"{\"pageMode\": null}",
    "\ufeff{\"journalsFolder\":\"./Dziennik//2026/\",\"newPagesFolder\":\"Strony\\\\Nowe\",\"journalFileFormat\":\" dd.MM.yyyy \","
    "\"templatesFolder\":\"Szablony\",\"journalTemplate\":\"Szablony/dzień.md\",\"attachmentsFolder\":\"Załączniki\","
    "\"weekStartsOn\":6,\"defaultReminderTime\":\"07:05\"}".encode(),
    b"{\"journalMode\":\"document\",\"pageMode\":\"outline\"}", b"{\"journalMode\":\" Document \",\"pageMode\":\"OUTLINE\"}",
    "{\"pageMode\":\"kanban\",\"przyszłość\":\"żółw\"}".encode(),
    "{\"journalsFolder\":\"Dziennik\",\"weeklyFolder\":\"Dziennik/Tygodnie\",\"weeklyFileFormat\":\" 'Tydzień' ww yyyy \","
    "\"weeklyTemplate\":\"szablony/tydzień.md\",\"monthlyFileFormat\":\"yyyy-MM-dd\",\"monthlyTemplate\":\"szablony/miesiąc.md\"}".encode(),
    "{\"flashcards\":{\"tags\":[\"#Fiszki\",\" flashcards/Język \",\"fiszki\",\"a b\"]}}".encode(),
    "{\"flashcards\":{\"tags\":\"#Fiszki, żółwie  #słówka\"}}".encode(),
    b"{\"flashcards\":{\"przysz\xc5\x82o\xc5\x9b\xc4\x87\":[1,2],\"clozeCurly\":true},\"inne\":\"\xc5\xbc\xc3\xb3\xc5\x82w\"}",
    b"{\"flashcards\":\"x\"}", b"{\"flashcards\":[1]}", b"{\"flashcards\":{\"clozeBold\":true}}",
    "{\"themePage\":\"Motywy/Sepia ciepła.md\"}".encode(), b"{\"themePage\":\"Motywy/obraz.png\"}",
    b"{\"themePage\":\".obsidian/theme.md\"}", b"{\"themePage\":\"../inny/Motyw.md\"}", b"{\"themePage\":3}",
]


# ---- moment and Qt formats ----------------------------------------------------------------------

MOMENT_TESTS = ["YYYY-MM-DD", "DD.MM.YYYY", "YYYY/MM/YYYY-MM-DD", "D.M.YY", "YYYYMMDD", "D MMMM YYYY",
                "ddd, D MMM YYYY", "dddd, DD.MM.YYYY", "[Dzień] YYYY-MM-DD", "[Notatka z] DD.MM.YY",
                "YYYY-MM-DD \\Ż", "YYYY[]-MM-DD", "[Dzień][ z] DD.MM.YYYY", "\\D\\z DD.MM.YYYY",
                "[Ł]\\ó YYYY-MM-DD", "[a]-[b] YYYY-MM-DD", "Do MMMM YYYY", "gggg-[W]ww", "YYYY-[W]WW",
                "YYYY-MM-DD HH:mm", "X", "YYYY-DDDD", "YYYY-MM-DD d", "YYYY-Q", "Y-MM-DD", "YYYY-MM-DD-ź",
                "[l'été] YYYY-MM-DD", "YYYY'MM'DD", "[niezamknięty YYYY", ""]
MOMENT_PARTS = ["YYYY", "YY", "Y", "YYY", "YYYYY", "M", "MM", "MMM", "MMMM", "MMMMM", "D", "DD", "DDD", "Do", "d",
                "dd", "ddd", "dddd", "ddddd", "-", ".", "/", " ", ", ", "[Dzień]", "[]", "[a]", "\\Ż", "\\", "[",
                "]", "'", "ż", "ź", "🦕", "\U0001d400", "_", "W", "w", "Q", "x", "[ ]", "\\[", "[[x]", "1", "\t"]


def moment():
    # (No escaped character beyond the BMP: the C++ escapes one UTF-16 unit, half of it — a
    # difference of the port, pinned by tests/obsidian.rs.)
    while True:
        text = "".join(rng.choice(MOMENT_PARTS) for _ in range(rng.randint(0, 6)))
        if not any(a == "\\" and ord(b) > 0xFFFF for a, b in zip(text, text[1:])):
            return text


QT_PARTS = ["yyyy", "yy", "y", "MM", "M", "MMM", "MMMM", "dd", "d", "ddd", "dddd", "-", ".", "/", " ", "'x'", "''",
            "'", "ww", "HH", "h", "ap", "ż", "_", "t", "zzz"]


def qt_format():
    return "".join(rng.choice(QT_PARTS) for _ in range(rng.randint(0, 6)))


# ---- Obsidian -----------------------------------------------------------------------------------

def obsidian_file(kind):
    r = rng.random()
    if r < 0.35:
        return None
    if r < 0.45:
        return rng.choice([b"{ zepsuty", b"[\"Dziennik\"]", b"nie JSON", b"", b"[1, 2", b"\xef\xbb\xbf{}", b"{}",
                           b"null", b"\"x\""])
    if kind == "daily":
        o = {}
        for key, pool in (("folder", FOLDERS + ["/Życie/Dziennik", "Dziennik/", "journals/Obsidian"]),
                          ("format", MOMENT_TESTS + [moment()]), ("template", FILES + ["Szablony/Dzień"])):
            if rng.random() < 0.7:
                o[key] = pick_wrong() if rng.random() < 0.15 else rng.choice(pool)
        doc = dumps(o)
    elif kind == "app":
        o = {"promptDelete": False} if rng.random() < 0.3 else {}
        if rng.random() < 0.8:
            o["attachmentFolderPath"] = pick_wrong() if rng.random() < 0.15 else rng.choice(
                ["/", "", "./", "./obrazy", ".", "Załączniki/", "Assets", "assets", " Załączniki ", "..", ".obrazy"])
        doc = dumps(o)
    elif kind == "templates":
        o = {}
        if rng.random() < 0.8:
            o["folder"] = pick_wrong() if rng.random() < 0.15 else rng.choice(FOLDERS + ["Templates", "Szablony/"])
        doc = dumps(o)
    else:
        if rng.random() < 0.5:
            doc = dumps({"daily-notes": rng.choice([True, False, "false", 0, None]), "templates": True})
        else:
            doc = dumps(rng.sample(["file-explorer", "daily-notes", "templates", "graph"], rng.randint(0, 3)))
    return b"\xef\xbb\xbf" + doc if rng.random() < 0.05 else doc


TRACKED = ["journals/2026-10-01.md", "Journals/2026-10-01.md", "journals/26.10.2026.md", "journals/zdjęcie.png",
           "journalsy/a.md", "2026-10-27.md", "Zakupy.md", "Archiwum/2026-10-27.md", "templates/journal.md",
           "templates/spotkanie.md", "Templates/Spotkanie.md", "assets/zdjęcie.png", "Assets/żaba.png",
           "Załączniki/żaba.jpg", "Dziennik/2026/10/27.10.2026.md", "journals/Obsidian/26.10.2026.md",
           "Szablony/Dzień.md", "2026-1-27.md", "2026-10-27.MD", "2026-10-27.md\n", "x/2026-10-27.md",
           "Dziennik/a.md", "Szablony/x.md", "Miesiące/2026-10.md", "JOURNALS/x.md", "ﬁle.md"]


def file_field(data):
    return b"-" if data is None else b"+" + data


# ---- notes --------------------------------------------------------------------------------------

YAML_VALUES = {
    "weekStartsOn": ["0", "3", "wtorek", "1.5", "7", "\"1\"", "8", "-1", "", "[1]"],
    "defaultReminderTime": ["\"08:30\"", "07:15", "'7:15'", "25:00", "8", "~", "\"\""],
    "journalsFolder": ["Dziennik", "\"Życie/Dziennik\"", "''", "5", "[a, b]", "\"./a//b/\"", "null"],
    "journalFileFormat": ["dd.MM.yyyy", "x", "\"yyyy-MM-dd\"", "'yyyy'", "yyyy-MM"],
    "journalMode": ["document", "outline", "kanban", "Document"],
    "pageMode": ["outline", "\"document\"", "1"],
    "attachmentsFolder": ["Załączniki", "assets", "\"\"", "true"],
    "templatesFolder": ["templates", "Szablony"],
    "themePage": ["\"Motywy/Sepia.md\"", "obraz.png", "''"],
    "weeklyFileFormat": ["\"yyyy-'W'ww\"", "ww", "\"'Tydzień' ww yyyy\""],
    "monthlyFolder": ["Miesiące", "''"],
    "version": ["1", "2"],
    "nieznany": ["żółw", "[1, 2]", "{a: 1}"],
}
FLASH_YAML = ["flashcards:\n  tags: [fiszki, słówka]\n  clozeBold: true",
              "flashcards:\n  tags:\n    - \"#Fiszki\"\n    - żółw\n  baseEase: 300",
              "flashcards: {clozeCurly: true, easyBonus: 1.5}", "flashcards: nie",
              "flashcards:\n  singleLineSeparator: \" → \"\n  maxNoteInterval: 99999",
              "flashcards:\n  fsrsWeights: [1, 2, 3]", "flashcards:\n  przyszłość: [1, 2]\n  loadBalance: false"]


def note():
    if rng.random() < 0.08:
        return rng.choice(["", "# Ustawienia\n", "brulion: settings\n", "---\nbrulion: settings\n",
                           "---\r\nbrulion: Settings\r\n---\r\n", "---\nbrulion: document\n---\n",
                           "---\nbrulion: settings\n: : [\n---\n", "\ufeff---\nbrulion: settings\n---\nx\n"])
    lines = []
    r = rng.random()
    if r < 0.75:
        lines.append(rng.choice(["brulion: settings", "brulion: Settings", "brulion:  settings ", "Brulion: settings",
                                 "brulion: \"settings\"", "brulion: document"]))
    for key in rng.sample(list(YAML_VALUES), rng.randint(0, 4)):
        lines.append(f"{key}: {rng.choice(YAML_VALUES[key])}")
    if rng.random() < 0.3:
        lines.append(rng.choice(FLASH_YAML))
    if rng.random() < 0.1:
        lines.append(rng.choice(["  - zgubiony", ": :", "x: [", "# komentarz", "a: b # c"]))
    rng.shuffle(lines)
    body = rng.choice(["# Ustawienia notatnika\n\nTydzień od niedzieli.\n", "", "Moje notatki o ustawieniach.\n",
                       "Zwykła notatka.\n", "---\n", "\n\n- [[Dom]]\n"])
    text = "---\n" + "\n".join(lines) + "\n---\n" + body
    if rng.random() < 0.2:
        text = text.replace("\n", "\r\n")
    if rng.random() < 0.05:
        text = "\ufeff" + text
    if rng.random() < 0.05:
        text = body
    return text


SET_KEYS = ["journalsFolder", "weekStartsOn", "flashcards", "brulion", "defaultReminderTime", "nowy klucz",
            "tags", "", "a: b", "żółw"]
SET_VALUES = ["Dziennik", 2, 0, {"tags": ["żółw"]}, {"a": {"b": [1, 2]}}, [], {}, [1, "x", None], None, True, 1.5,
              "08:30", "a: b", "", "\"quoted\"", "line\nbreak", -0.0, 1e20, "  space  ", "#tag", "[x]", "🦕"]


# ---- paths --------------------------------------------------------------------------------------

SEGMENTS = ["a", "b.md", "Książki", "Żółw", "Lalka.md", ".trash", ".brulion", "config.json", "dictionary.txt",
            "comments", "x.md", ".md", "a (20261014-101112).md", "x (20261002-090000) 3.md", "Notatki (20261001-080000)",
            "a (20261014-101112) b.md", "a (2026).md", "a (20261014-101112) 2", "a (20261014-101112).tar.gz",
            "plik.tar.gz", "Raport.PDF", ".env", "v1.0", "Archiwum.2025", "~syncthing~a.md.tmp", ".obsidian", "app.json",
            ".brulion-tmp-0123456789abcdef", ".brulion-tmp-0123456789ABCDEF", ".brulion-tmp-0123456789abcde",
            ".brulion-tmp-01234567-89ab-cdef-0123-456789abcdef", ".brulion-tmp-CaseProbe-a1B2c3",
            ".brulion-tmp-CaseProbe-a1B2c", ".brulion-tmp-1x3z", "Tablica.canvas", "a.MD", "zdjęcie.png",
            "Strona.sync-conflict-20261014-101010-ABCDEFG.md", "a.markdown", "Zakupy", "a b", "🦕.json",
            "a (20261014-101112) 2.md", " (20261014-101112)", "x (20261014-101112) 2 3.md", "Thumbs.db",
            ".DS_Store", "node_modules", "logseq", "a.excalidraw", "x.TXT", "a.Base", "ż.ics"]


def vault_path():
    return "/".join(rng.choice(SEGMENTS) for _ in range(rng.randint(0, 4)))


# ---- the corpus ---------------------------------------------------------------------------------

def corpus():
    items = []

    def add(mode, *fields):
        parts = [f.encode() if isinstance(f, str) else f for f in fields]
        items.append((mode, F.join(parts)))

    for doc in TEST_CONFIGS:
        add("config", doc)
    for _ in range(3500):
        add("config", config_bytes())
    for _ in range(800):
        add("reserialize", config_bytes(), config_bytes())
    for m in MOMENT_TESTS:
        add("moment", m)
    for _ in range(1500):
        add("moment", moment())
    for f in FORMATS + WEEK_FORMATS + MONTH_FORMATS:
        add("usable", f)
    for _ in range(600):
        add("usable", qt_format())
    for _ in range(2000):
        tracked = G.join(rng.sample(TRACKED, rng.randint(0, 4)))
        add("obsidian", file_field(obsidian_file("daily")), file_field(obsidian_file("app")),
            file_field(obsidian_file("templates")), file_field(obsidian_file("core")), tracked,
            rng.choice(["0", "0", "1", "2"]))
    for p in TRACKED + ["Dziennik/27.10.2026.md", "journalsy/a.md", "Szablony/Dzień.md", "templates/journal.md"]:
        for kind in ("0", "1", "2"):
            add("depends", p, kind)
    for _ in range(300):
        add("depends", vault_path(), rng.choice(["0", "1", "2"]))
    for _ in range(1000):
        add("note", note())
    for _ in range(1200):
        add("merged", config_bytes() if rng.random() < 0.8 else b"", note())
    for _ in range(400):
        add("mergedover", rng.choice(["0", "1", "2"]), note())
    for _ in range(500):
        add("changed", config_bytes(), config_bytes())
    for _ in range(900):
        n = note() if rng.random() < 0.7 else ""
        add("migrate", config_bytes(), n, rng.choice(["pl", "en", "", "de"]))
    for _ in range(900):
        value = rng.choice(SET_VALUES)
        encoded = b"" if rng.random() < 0.15 else json.dumps([value], ensure_ascii=False).encode()
        add("with", note(), rng.choice(SET_KEYS), encoded)
    words = ["Kraków", "kraków", "żółw", " żółw ", "", "  ", "x" * 100, "x" * 101, "🦕" * 50, "🦕" * 51, "a\r",
             "\ue000", "\U0001f995", "Ą", "ą", "z", "Z", "ß", "ẞ"]
    for _ in range(400):
        add("dict", "\n".join(rng.choice(words) for _ in range(rng.randint(0, 8))))
    apply_values = {
        "tags": ["#Fiszki, Języki", {"sl": ["#A", "b"]}, [1, 2], 5, "", {"sl": []}, ["a"]],
        "clozeBold": [True, "true", 1, False], "clozeCurly": [True, "yes"],
        "multilineEndMarker": [" ---", "a\nb", 5, ""], "singleLineSeparator": ["a\nb", 5, " → ", "x" * 41],
        "reviewTags": ["#Powtórka, nauka", "", 5, {"sl": ["#X"]}],
        "baseEase": [280, 1001, "260", "260,5", True, " 300 ", 130.0, "1e2"],
        "easyBonus": [1.6, "dużo", " 1,45 ", "1.5", 5.5],
        "lapsesIntervalChange": [0.4, "0,3", 2], "maxNoteInterval": [3650, 0, "36525"],
        "loadBalance": [False, 1, "false"],
        "foldersToIgnore": ["Archiwum, Kursy/*/*.md", "", {"sl": [" a ", "a", ""]}, [1, "x"], 5],
        "tagsToIgnore": ["#Szkic", ""], "noteTagsToIgnore": [{"sl": ["#Wstrzymane"]}],
        "clozePatterns": ["<<[123;;]answer[;;hint]>>\n\n|[123;;]answer[;;hint]|", ["a", "a"]],
        "fsrsWeights": [[0.212, 1.2931, 2.3065, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796, 1.4835,
                         0.0614, 0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.9],
                        "0.3, 1.2931, 2.3065, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796, 1.4835, "
                        "0.0614, 0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.2",
                        [1, 2, 3], "1, 2, dużo", 5, "", {"sl": ["1"]}, ["1"] * 21, "1;2;3"],
        "nope": [1], "openRandomNote": [True], "clozesAsInputs": [False],
    }
    for _ in range(1200):
        values = {k: rng.choice(apply_values[k]) for k in rng.sample(list(apply_values), rng.randint(0, 4))}
        tags = G.join(rng.sample(TAGS, rng.randint(0, 4)))
        add("apply", config_bytes() if rng.random() < 0.5 else b"{}", json.dumps(values, ensure_ascii=False), tags)
    rows = [("a/b/c.md", "a", "b"), ("c.md", "", ""), ("Książki/Żółw/Lalka.md", "Książki", "x"), ("", "", ""),
            ("a/b.md", "a", ""), ("a", "a", "Archiwum/a"), ("ab/c.md", "a", ""), ("x.md", "", "b"),
            ("a b/c.md", "a", ""), (".trash/a/b/c.md", ".trash", "y"),
            ("Projekty/Dom/ściana.md", "Projekty", "Archiwum/Projekty 2025")]
    for p, dirr, other in rows:
        add("paths", p, dirr, other)
    for _ in range(2500):
        p = vault_path()
        r = rng.random()
        dirr = p.rsplit("/", rng.randint(1, 2))[0] if r < 0.5 and "/" in p else rng.choice(["", "a", ".trash", p])
        add("paths", p, dirr, rng.choice(["", "b", " 3", "Archiwum/x", " (20261014-101112)"]))
    for raw in [b"\xef\xbb\xbfza\xc5\xbc\xc3\xb3\xc5\x82\xc4\x87\r\n", b"a\r\nb\rc\n", b"",
                b"\xef\xbb\xbf\xef\xbb\xbfx", b"\xef\xbb", b"\xff\xfe", b"\xc5", b"a\xe2\x82b", b"\xf0\x9f\xa6\x95"]:
        add("decode", raw)
    for _ in range(300):
        add("decode", bytes(rng.choice([0x61, 0xc5, 0xbc, 0xef, 0xbb, 0xbf, 0xff, 0x80, 0xe2, 0x82, 0xac, 0x0a, 0xf0,
                                        0x9f, 0xa6, 0x95, 0xed, 0xa0])
                           for _ in range(rng.randint(0, 10))))
    return items


def main():
    oracle = sys.argv[1]
    dump = sys.argv[2] if len(sys.argv) > 2 else None
    items = corpus()
    data = "".join(f"{mode} {inp.hex()}\n" for mode, inp in items).encode()
    env = dict(os.environ, TZ="UTC")
    lines = subprocess.run([oracle], input=data, capture_output=True, check=True, env=env).stdout.decode().splitlines()
    assert len(lines) == len(items), (len(lines), len(items))
    if dump:
        os.makedirs(dump, exist_ok=True)
    with open(OUT, "wb") as out, gzip.GzipFile(fileobj=out, mode="wb", compresslevel=9, mtime=0) as gz:
        f = io.TextIOWrapper(gz, encoding="ascii")
        for i, ((mode, inp), answer) in enumerate(zip(items, lines)):
            raw = bytes.fromhex(answer)
            f.write(f"{mode}\t{inp.hex()}\t{hashlib.sha256(raw).hexdigest()}\n")
            if dump:
                with open(os.path.join(dump, f"{i:05}.txt"), "wb") as d:
                    d.write(raw)
        f.flush()
    print(len(items), "inputs")


if __name__ == "__main__":
    main()

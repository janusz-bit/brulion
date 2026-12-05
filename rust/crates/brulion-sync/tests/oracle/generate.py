#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt.gz: records for the sync module and what the C++ answered.

    python3 -I tests/oracle/generate.py <the built oracle> [<seed> [<output>]]

The oracle is `oracle.cpp` here (built by build.sh), run with TZ=UTC. Records (oracle.cpp names
their kinds): three-way merges of generated Polish notes (LF, CRLF, lone CR, no final newline,
edits, insertions and deletions on both sides, flashcards' scheduling comments and Logseq card
properties), diff3 regions, unions, card states, JSON and word-set merges, conflict copies' names,
multistatus documents (prefixes, propstats, statuses, sizes, dates, malformed ones), HTTP dates,
status lines, ETags, URLs and hrefs, sync-history and sync-state JSON, encrypted names, files and
listings (fixed keys and nonces), key files. Each fixture line: the record as hex, a tab, the
oracle's answer as hex.
"""
import gzip
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_oracle.txt.gz")
F, R, I, J = "\x1f", "\x1e", "\x1d", "\x1c"

WORDS = ["- [ ] kupić mleko", "- zadzwonić do mamy", "Zażółć gęślą jaźń", "", "# Dziennik", "- 08:00 kawa",
         "źdźbło", "Łódź", "  - wcięty punkt", "\t", " ", "- [x] zrobione ✅ 2026-11-20", "😀 emoji", "a::b",
         "Stolica Peru::Lima", "---", "```", "> cytat", "- [[Ludzie/Łucja]]", "__proto__"]


def word(r):
    if r.random() < 0.15:
        return "".join(r.choice("abcąćęłńóśźż -#*") for _ in range(r.randrange(0, 9)))
    return r.choice(WORDS)


def sm2(r):
    return f"{r.choice(['2026-11-2', '2026-12-0', '2000-01-0', '2025-02-2'])}{r.randrange(1, 10)},{r.randrange(-3, 40)},{r.choice([250, 230, 270])}"


def iso(r):
    day = f"2026-11-{r.randrange(10, 29):02d}"
    time = f"{r.randrange(0, 24):02d}:{r.randrange(0, 60):02d}:{r.randrange(0, 60):02d}"
    zone = r.choice(["Z", ".000Z", ".123Z", "+02:00", "-05:30", "", "+0100", "z"])
    return r.choice([f"{day}T{time}{zone}", f"{day} {time}{zone}", day, "zły czas", f"{day}T24:00:00Z"])


def fsrs(r):
    return f"fsrs,{iso(r)},3,3.17,5.28,2,{r.randrange(1, 9)},0,0,{iso(r)}"


def comment(r):
    segs = [r.choice([sm2, fsrs])(r) for _ in range(r.randrange(1, 4))]
    if r.random() < 0.1:
        segs.append(" ")
    return "<!--SR:!" + "!".join(segs) + "-->"


def card_line(r):
    k = r.randrange(8)
    if k == 0:
        return f"{r.choice(['pies::dog', 'kot::cat', '==Rysy== w ==Tatrach==', 'Odpowiedź'])} {comment(r)}"
    if k == 1:
        return comment(r)
    if k == 2:
        return f"  card-last-reviewed:: {iso(r)}"
    if k == 3:
        return f"  card-repeats:: {r.randrange(1, 9)}"
    if k == 4:
        return f"  card-fsrs:: {iso(r)},3,3.1,5.2,2,{r.randrange(9)},0,0,{iso(r)}"
    if k == 5:
        return f"{r.choice(['\t', ' ', ''])}Card-Interval:: {r.randrange(9)}"
    if k == 6:
        return f"A::B {comment(r)} ^blok"
    return word(r)


def lines(r, n, cards=False):
    return [card_line(r) if cards and r.random() < 0.5 else word(r) for _ in range(n)]


def edited(r, base, cards=False):
    out = []
    if r.random() < 0.2:
        out += lines(r, r.randrange(1, 3), cards)
    for line in base:
        op = r.randrange(12)
        if op == 0:
            continue
        if op == 1:
            out.append(line + " (zmiana)")
        elif op == 2 and cards:
            out.append(card_line(r))
        else:
            out.append(line)
        if op == 11:
            out += lines(r, r.randrange(1, 3), cards)
    if r.random() < 0.3:
        out += lines(r, r.randrange(1, 3), cards)
    return out


def text(r, ls):
    eol = r.choice(["\n", "\r\n", "\n", "mixed"])
    if eol == "mixed":
        out = "".join(l + r.choice(["\n", "\r\n", "\r\n", "\r"]) for l in ls)
    else:
        out = eol.join(ls) + (eol if ls and r.random() < 0.8 else "")
    return out


def merge_records(r, n):
    out = []
    for _ in range(n):
        cards = r.random() < 0.35
        base = lines(r, r.randrange(0, 14), cards)
        a = edited(r, base, cards)
        b = a if r.random() < 0.05 else edited(r, base, cards)
        if r.random() < 0.05:
            base = []
        out.append(F.join(["M", text(r, base), text(r, a), text(r, b)]))
    return out


def list_records(r, n):
    out = []
    for _ in range(n):
        cards = r.random() < 0.3
        base = lines(r, r.randrange(0, 10), cards)
        a, b = edited(r, base, cards), edited(r, base, cards)
        out.append(F.join(["D", R.join(a), R.join(base), R.join(b)]))
        out.append(F.join(["U", R.join(a), R.join(b)]))
        n = r.randrange(1, 4)
        cb = [card_line(r) for _ in range(n)] if r.random() < 0.7 else []
        ca = [card_line(r) if r.random() < 0.5 else (cb[i] if cb else card_line(r)) for i in range(n)]
        cr = [card_line(r) if r.random() < 0.5 else (cb[i] if cb else card_line(r)) for i in range(n)]
        out.append(F.join(["C", R.join(cb), R.join(ca), R.join(cr), str(r.randrange(3))]))
        out.append(F.join(["K", card_line(r)]))
    return out


def json_value(r, depth=0):
    k = r.randrange(7 if depth < 2 else 5)
    if k == 0:
        return str(r.randrange(-5, 5))
    if k == 1:
        return r.choice(['"journals"', '"dziennik"', '"ź"', '""', '"\\u0105"'])
    if k == 2:
        return r.choice(["true", "false", "null"])
    if k == 3:
        return r.choice(["1.5", "1e3", "0.1", "-0", "1E400"])
    if k == 4:
        return '"' + r.choice(["a", "b", "Łódź"]) + '"'
    if k == 5:
        return "[" + ",".join(json_value(r, depth + 1) for _ in range(r.randrange(3))) + "]"
    return json_object(r, depth + 1)


def json_object(r, depth=0):
    keys = ["a", "b", "journalsFolder", "weekStartsOn", "ą", "__proto__", "x y"]
    items = [f'"{r.choice(keys)}":{json_value(r, depth)}' for _ in range(r.randrange(0, 5))]
    return "{" + ",".join(items) + "}"


def json_text(r):
    k = r.randrange(10)
    if k == 0:
        return r.choice(["", " ", "garbage", "[1]", "{oops", "﻿{}", "null", '{"a":1}x'])
    return ("﻿" if r.random() < 0.05 else "") + json_object(r) + r.choice(["", "\n", " "])


def dict_text(r):
    words = ["kot", "pies", "Kraków", "kraków", "żółw", "Łódź", "źdźbło", " kot ", "", "ą" * 101, "ę" * 100]
    return r.choice(["\n", "\r\n"]).join(r.choice(words) for _ in range(r.randrange(0, 6))) + r.choice(["", "\n"])


DEVICES = ["laptop", "Mój laptop", "  Pixel 8 / Łukasz  ", "a.b:c", "///", "", "moj_pc-2", "x" * 100,
           "x" * 39 + " y", "x" * 39 + "𠀀𠀀", "x" * 38 + "𠀀y", "𠀀 telefon", "😀 telefon", "--a--", "Ǆ-٣",
           "é NFD", "K", "tab\tname"]
NAMES = ["Notatka.md", "journals/2026-10-14.md", "assets/zdjęcie.png", "README", "a.b/.hidden", "Plan.md",
         "dir/Zażółć.md", ".md", "a.", "x/y/z.tar.gz", "Łódź/", "ę.ę.ę"]


def conflict_name(r):
    stem = r.choice(["Notatka", "dir/Zażółć", "", "a.conflict-x", "a\nb", "x/y.z", "😀"])
    device = r.choice(["pc", "Mój-laptop", "a-b", "", "x-20261014-090507", "٣", "a\nb"])
    date = r.choice(["20261014", "2026101", "٢٠٢٦١٠١٤", "𝟐𝟎𝟐𝟔𝟏𝟎𝟏𝟒", "20261014x"])
    time = r.choice(["090507", "09050", "٠٩٠٥٠٧"])
    tail = r.choice(["", " 2", " 12", " x", ".md", ".png", ".a.b", ".md\n", "\n", ". md", ".m/d", " 2.md"])
    return f"{stem}.conflict-{device}-{date}-{time}{tail}"


def conflict_records(r, n):
    out = []
    for _ in range(n):
        stamp = f"{r.randrange(1990, 2100)}{r.randrange(1, 13):02d}{r.randrange(1, 29):02d}{r.randrange(24):02d}{r.randrange(60):02d}{r.randrange(60):02d}"
        out.append(F.join(["N", r.choice(NAMES), r.choice(DEVICES), stamp]))
        out.append(F.join(["B", conflict_name(r)]))
    for _ in range(n // 5):
        files = [conflict_name(r) if r.random() < 0.5 else r.choice(NAMES) for _ in range(r.randrange(8))]
        files += [f"a.sync-conflict-2026101{r.randrange(10)}-101010-ABCDEF{r.randrange(10)}.md" for _ in range(r.randrange(3))]
        files = [f + "/" if r.random() < 0.1 else f for f in files]
        out.append(F.join(["F", R.join(files)]))
    return out


def http_date(r):
    days = ["Tue", "Tuesday", "", "Śr"]
    months = ["Oct", "oct", "OCT", "October", "Paź", "Xyz", "Feb", "Sep", "Kov"]
    day = r.choice(["14", "6", "31", "29", "0", "٣"])
    year = r.choice(["2026", "26", "94", "1994", "0000", "70", "69", "12345"])
    t = r.choice(["08:00:00", "8:00", "25:00:00", "23:59:60", "10:00"])
    zone = r.choice([" GMT", " UTC", " UT", " Z", " +0200", " -05:30", "", " +2", " gmt", " +٠٢٠٠"])
    k = r.randrange(5)
    if k == 0:
        return f"{r.choice(days)}, {day} {r.choice(months)} {year} {t}{zone}"
    if k == 1:
        return f"{r.choice(days)}, {day}-{r.choice(months)}-{year} {t}{zone}"
    if k == 2:
        return f"Sun {r.choice(months)} {r.choice(['6', ' 6', '16'])} {t} {year}"
    if k == 3:
        return iso(r)
    return r.choice(["wczoraj", "", "  ", "Tue, 14 Oct 2026 08:00:00 GMT\n", "\t2026-10-14T08:00:00Z "])


def prop(r, name, value):
    p = r.choice(["d:", "D:", "lp1:", "", "oc:", "x:"])
    return f"<{p}{name}>{value}</{p}{name}>"


def multistatus(r):
    pre = r.choice(["d:", "D:", ""])
    ns = r.choice([' xmlns:d="DAV:"', ' xmlns:D="DAV:" xmlns:lp1="DAV:"', ' xmlns="DAV:"', ""])
    body = []
    for _ in range(r.randrange(0, 5)):
        props = []
        if r.random() < 0.7:
            props.append(prop(r, "getetag", r.choice(['"abc"', "&quot;5f1a&quot;", 'W/"77"', "00123", "", " \"x\" "])))
        if r.random() < 0.6:
            props.append(prop(r, "getlastmodified", http_date(r)))
        if r.random() < 0.6:
            props.append(prop(r, "getcontentlength", r.choice(["1234", "-5", "12.7", "dużo", "9223372036854775808", " 42 ", "1e30", "inf", "5000000000"])))
        if r.random() < 0.6:
            props.append(r.choice([f"<{pre}resourcetype><{pre}collection/></{pre}resourcetype>", f"<{pre}resourcetype/>"]))
        if r.random() < 0.3:
            props.append(prop(r, "fileid", r.choice(["00000123ocabc", " 42 ", ""])))
        if r.random() < 0.2:
            props.append(prop(r, "version-author", r.choice(["jan", " Łucja "])))
        status = r.choice(["", f"<{pre}status>HTTP/1.1 200 OK</{pre}status>", f"<{pre}status>HTTP/1.1 404 Not Found</{pre}status>",
                           f"<{pre}status>garbage</{pre}status>"])
        propstat = f"<{pre}propstat><{pre}prop>{''.join(props)}</{pre}prop>{status}</{pre}propstat>"
        href = r.choice(["/remote.php/dav/files/jan/Notatki/", "/a%20b.md", "http://h/dav/x.md", "", " /c ", "/Za%C5%BC.md"])
        rstatus = r.choice(["", "", f"<{pre}status>HTTP/1.1 404 Not Found</{pre}status>"])
        extra = r.choice(["", "<x:extra><d:href>/nie-ten</d:href></x:extra>", "<!-- komentarz -->"])
        body.append(f"<{pre}response><{pre}href>{href}</{pre}href>{extra}{rstatus}{propstat}{propstat if r.random() < 0.2 else ''}</{pre}response>")
    doc = f'<?xml version="1.0"?>\n<{pre}multistatus{ns}>' + "\n".join(body) + f"</{pre}multistatus>"
    k = r.randrange(12)
    if k == 0:
        doc = doc[: r.randrange(len(doc))]
    elif k == 1:
        doc = r.choice(["", "<html><body>Login</body></html>", "not xml", "<a><b></a>", '{"error":1}'])
    elif k == 2:
        doc += r.choice(["<x/>", "trailing", " "])
    return doc


URLS = ["https://h/a%20b/%C5%BC.md?x=1", "/a%20b/", "https://h/a/../b/x.md#frag", "https://h", "https://h/./a//b/",
        "http://h:8080/dav/%zz/", "https://h/a/%2F/b", "file:///tmp/a/../b", "https://ą.pl/ść", "https://h/a b/c",
        "HTTPS://H/X", "notaurl", "https://h/../../x", "https://h/a?b#c/d", "https://[::1]/x", "1http://x/y",
        "https://jan:x@h/a/", "https://h/remote.php/dav/files/jan/Notatki/Dziennik/"]


def url_records(r, n):
    out = []
    for _ in range(n):
        u = r.choice(URLS)
        out.append(F.join(["P", u]))
        out.append(F.join(["Q", r.choice(["notatka.md", " sub/%C4%87.md ", "https://other/dav/x.md", "/dav/%C5%BC/", "a?x", "%zz"]), u]))
        out.append(F.join(["R", r.choice(["/dav/files/jan/N/a.md", "/DAV/files/jan/N/", "/dav/files/jan/N/../x", "/dav", "/dav/N/Łódź/Ćma.md",
                                          "/dav/Zażół/a.md", "/dav//N/./a"]),
                           r.choice(["/dav/files/jan/N", "/dav/files", "/dav/N", "/dav/Zażół", "/", ""])]))
        out.append(F.join(["V", r.choice(["https://cloud.example.com", "cloud.example.com/", "  cloud.example.com///  ",
                                          "http://192.168.1.10:8080/nextcloud/", "https://cloud.example.com/nc/index.php/apps/files/?dir=/",
                                          "https://cloud.example.com/apps/files/", "https://cloud.example.com/login",
                                          "https://jan:Zażółć@cloud.example.com/", "jan:tajne@h.pl", "h.pl/remote.php",
                                          "h.pl/REMOTE.PHP/dav\n", "h.pl/login\n?x"]),
                           r.choice(["jan", "jan.kowalski@poczta.pl", "Łukasz Ż", " é "]),
                           r.choice(["Notatki", "Notatki/", "", "/", "./a/../b//c", "Dokumenty/Moje notatki/Zażółć", "..", "a\\b"])]))
        out.append(F.join(["G", r.choice(["%C5%BC", "abc", "100%", "a%zzb", "%FF%FE", "Moje%20notatki", "a%2Fb", "%EF%BB%BFx",
                                          "a b/ż#?.md", "/a//b/", "", "100%.md", "https://h/a//", "///", "%ED%A0%80"])]))
        out.append(F.join(["E", r.choice(['"abc"', 'W/"abc"', 'w/"abc"', " &quot;abc&quot; ", "", "plain", '"', "&quot;&quot;", 'W/', ' "é" '])]))
        out.append(F.join(["S", r.choice(["HTTP/1.1 207 Multi-Status", "HTTP/1.1 404 Not Found", "garbage", "", "1234", "x 200x", "HTTP/1.1 ٢٠٠ OK", "_200 500"])]))
        out.append(F.join(["H", http_date(r)]))
        out.append(F.join(["T", str(r.choice([0, 1, 1_790_000_000_000, 253402300799999, 86_399_999, r.randrange(0, 4_000_000_000_000)]))]))
    return out


def history_json(r):
    phases = ",".join('{"p":"%s","s":%d,"d":%d,"i":%d,"b":%d}' % (r.choice(["connect", "list-remote", "transfer", "zła"]),
                                                                    r.randrange(100), r.randrange(100), r.randrange(9), r.randrange(999))
                      for _ in range(r.randrange(3)))
    errors = ",".join('{"path":%s,"message":"%s","code":"locked","status":%d}' % (r.choice(['"Żółw.md"', "5"]), r.choice(["x", "GET https://jan:tajne@h/a.md?token=abc"]), r.randrange(600))
                      for _ in range(r.randrange(3)))
    fields = {
        "n": r.choice(["1", "17", "0", "-3", '"x"', "1.5"]),
        "trigger": r.choice(['"timer"', '"edit"', '"księżyc"', "3"]),
        "started": r.choice(['"2026-10-18T14:03:22.517"', '"2026-10-18T14:03:22Z"', '"2026-10-18T14:03:22.5+02:00"', "42", '"wczoraj"', '"2026-10-18"']),
        "finished": r.choice(['"2026-10-18T14:03:23.617"', '""', "null"]),
        "ms": r.choice(["1100", "-5", "1e3"]),
        "outcome": r.choice(['"ok"', '"files"', '"failed"', '"świetnie"']),
        "up": str(r.randrange(5)), "down": str(r.randrange(5)),
        "phases": "[" + phases + "]",
        "stats": r.choice(['{"requests":41,"methods":{"PROPFIND":41,"GET":2},"protocol":"h2","slowest":[{"m":"PROPFIND","p":"Dziennik/","s":207,"ms":1900,"b":900},{"m":5}]}', '"zepsute"', "{}"]),
        "errors": "[" + errors + "]",
        "conflictPaths": r.choice(['["Plan.md",5]', "[]", '"x"']),
        "repeats": r.choice(["1", "3", "0"]),
        "firstStarted": r.choice(['"2026-10-18T13:00:00.000"', '"x"']),
        "foldersNew": r.choice(["2", "-1"]),
        "code": r.choice(['"auth"', '""']),
        "message": r.choice(['"Basic amFuOnRham5l"', '"x"']),
        "localHash": r.choice(['"abc"', "5"]), "remoteEtag": r.choice(['"e"', '""']), "size": r.choice(["12", '"12"', "1.5"]),
        "mtime": r.choice(["1700000000000", "null", '"x"']), "syncedAt": "5", "checkedAt": r.choice(["0", "7"]),
        "remoteId": r.choice(['"00042oc"', '""']),
    }
    keys = [k for k in fields if r.random() < 0.85]
    return "{" + ",".join(f'"{k}":{fields[k]}' for k in keys) + "}"


def hexbytes(r, n):
    return bytes(r.randrange(256) for _ in range(n)).hex()


FIXED_SEALED = ("42524c4e011000006465666768696a6b6c6d6e6f707172737475767778797a7b3e465f7ac2268c09c2f8"
                "8854cdb8183f85b1e6fff218c93deea6eb16f1f0668963245e89f5d411a048a3b5")


def crypto_records(r, n):
    out = []
    for _ in range(n):
        name = r.choice(["Dziennik", "2026-11-28.md", "Zażółć gęślą jaźń.md", "", "a//b", "ż" * 71 + "a", "ż" * 72,
                         "qoz4ejjv7avkpwehdxllghvodubmsxc5rec2dui", "README.txt", "a/b/c", "😀"])
        out.append(F.join(["Z", name]))
        size = r.choice([0, 1, 18, r.randrange(0, 400), r.randrange(0, 400)]) if r.random() < 0.97 else r.choice([65535, 65536, 65537])
        sealed = FIXED_SEALED
        k = r.randrange(5)
        if k == 1:
            sealed = sealed[:-2]
        elif k == 2:
            sealed = sealed[:70] + ("0" if sealed[70] != "0" else "1") + sealed[71:]
        elif k == 3:
            sealed = hexbytes(r, r.randrange(0, 80))
        out.append(F.join(["L", hexbytes(r, size), str(r.randrange(256)), sealed,
                           str(r.choice([0, 31, 47, 48, 49, 65584, 65585, 65600, 131168, r.randrange(-5, 300000)]))]))
    return out


PLAN_NAMES = ["a.md", "A.md", "a.MD", "Dziennik/2026-10-14.md", "dziennik/2026-10-14.md", "Łódź.md", "łÓDŹ.md",
              "Zażółć.md", "ZAŻÓŁĆ.md", "b.png", "B.png", ".trash/x.md", ".brulion/config.json", ".GIT/hooks/x",
              "notatka.txt", "ß.md", "SS.md", "ǅ.md", "ǆ.md", "İ.md", "i̇.md", "😀.md", "z/ż.md", "Z/Ż.md"]
SYNC_PATHS = PLAN_NAMES + [".brulion/dictionary.txt", "x.tmp", ".x.md.swp", "logseq/bak/x.md", ".Obsidian/a.json",
                           "a/.git/x", "Notatki/.DS_Store", "~$plik.docx", "plik.md~", "a.canvas", "r.excalidraw",
                           "d.drawing", "a.csv", "x.MD", "y.Markdown", "c.json", "a.svg", "", "/", "a//b.md"]


def plan_records(r, n):
    out = []
    for _ in range(n):
        es = []
        for _ in range(r.randrange(0, 9)):
            flags = "".join(r.choice("01") for _ in range(5))
            es.append(r.choice(PLAN_NAMES) + I + flags)
        out.append(F.join(["EP", R.join(es)]))
    for p in SYNC_PATHS:
        out.append(F.join(["SP", p]))
    for _ in range(n // 4):
        out.append(F.join(["SP", r.choice(SYNC_PATHS) + r.choice(["", "/" + r.choice(SYNC_PATHS), ".tmp", "~"])]))
    blobs = [b"", b"\xef\xbb\xbf", b"\xef\xbb\xbfZa\xc5\xbc\xc3\xb3\xc5\x82\xc4\x87\n", b"\xb3\xf3d\xbc",
             "Zażółć gęślą jaźń\r\n".encode(), b"\xed\xa0\x80", b"\xf4\x90\x80\x80", b"\xc0\xaf", b"a\x00b",
             "😀".encode(), "😀".encode()[:3], b"\xef\xbb\xbf\xef\xbb\xbf"]
    for _ in range(n // 4):
        b = r.choice(blobs) + r.choice(blobs)
        out.append(F.join(["DT", b.hex()]))
    for b in blobs:
        out.append(F.join(["DT", b.hex()]))
    return out


def main():
    oracle = sys.argv[1]
    seed = int(sys.argv[2]) if len(sys.argv) > 2 else 2026
    out_path = sys.argv[3] if len(sys.argv) > 3 else OUT
    r = random.Random(seed)
    records = []
    records += merge_records(r, 4000)
    records += list_records(r, 800)
    for _ in range(400):
        records.append(F.join(["J", json_text(r), json_text(r), json_text(r)]))
        records.append(F.join(["W", dict_text(r), dict_text(r), dict_text(r)]))
        records.append(F.join(["Y", history_json(r)]))
    records += conflict_records(r, 400)
    records += [F.join(["X", multistatus(r)]) for _ in range(1200)]
    records += url_records(r, 300)
    records += crypto_records(r, 200)
    records += plan_records(r, 1200)
    env = dict(os.environ, TZ="UTC")

    def ask(batch):
        p = subprocess.run([oracle], input="".join(x.encode("utf-8").hex() + "\n" for x in batch).encode(),
                           capture_output=True, env=env, check=True)
        return p.stdout.decode().split("\n")[: len(batch)]

    answers = ask(records)
    # Encrypted folders: names the oracle encrypted, in URLs and listings.
    names = ["Dziennik", "Łódź", "a.md", "zły rozmiar.md", "Zażółć.md"]
    enc = {}
    for name, a in zip(names, ask([F.join(["Z", n]) for n in names])):
        enc[name] = bytes.fromhex(a).decode().split(I)[0][1:]
    base = "https://chmura.example.pl/remote.php/dav/files/jan/Notatki"
    path = "/remote.php/dav/files/jan/Notatki"
    extra = []
    for _ in range(300):
        extra.append(F.join(["O", r.choice([base, base + "/", " " + base + " "]),
                             r.choice([base + "/", base, base + "/Dziennik/", base + "/Zeszyt/Za%C5%BC%C3%B3%C5%82%C4%87.md",
                                       "https://chmura.example.pl/remote.php/dav/files/jan/Inny/a.md", base + "/" + "x" * 150,
                                       base + "/a//b", base + "/./a", base + "/a/../b", base.upper() + "/x"])]))
        hrefs = [path + "/", path + "/" + enc["Łódź"] + "/", path + "/" + enc["a.md"], path + "/" + enc["zły rozmiar.md"],
                 path + "/README.txt", "/remote.php/dav/files/jan/Inny/x", base + "/" + enc["Dziennik"] + "/" + enc["Zażółć.md"],
                 enc["a.md"], path + "/" + enc["a.md"].upper()]
        rs = []
        for _ in range(r.randrange(0, 6)):
            dir_ = r.random() < 0.3
            size = r.choice([0, 47, 48, 53, 65601, 100])
            rs.append(f"<d:response><d:href>{r.choice(hrefs)}</d:href><d:propstat><d:prop><d:getetag>\"e1\"</d:getetag>"
                      f"{'<d:resourcetype><d:collection/></d:resourcetype>' if dir_ else '<d:resourcetype/>'}"
                      f"<d:getcontentlength>{size}</d:getcontentlength></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>")
        doc = '<?xml version="1.0"?><d:multistatus xmlns:d="DAV:">' + "".join(rs) + "</d:multistatus>"
        if r.random() < 0.05:
            doc = "<html>login</html>"
        extra.append(F.join(["I", base, doc]))
    for i in range(12):
        extra.append(F.join(["A", r.choice(["Zażółć gęślą jaźń 2026", "krótkie", "  dwanaście zn  ", "x" * 30]),
                             str(r.choice([1, 2, 3])), str(r.randrange(256))]))
    records += extra
    answers += ask(extra)
    with gzip.open(out_path, "wt", encoding="ascii") as f:
        for rec, a in zip(records, answers):
            f.write(rec.encode("utf-8").hex() + "\t" + a + "\n")
    print(f"{len(records)} records -> {out_path}")


if __name__ == "__main__":
    main()

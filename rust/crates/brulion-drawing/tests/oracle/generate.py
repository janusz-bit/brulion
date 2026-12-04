#!/usr/bin/env python3
"""Writes the drawing module's differential test fixtures: inputs, and what the C++ module made
of them.

    python3 -I tests/oracle/generate.py <the built oracle> [<dump folder>]

tests/qt_oracle.txt: LZ-String, palette and freehand outline. tests/qt_oracle_module.txt.gz: the
rest of the module — scenes read and written (scene, payload), SVGs (svg), drawing files (file,
stringify), geometry (geometry, geo), edits (edit), plugin files (exmd), merges (merge,
mergefiles), the clipboard (clipboard), backdrops and page ranges (backdrop, pages). Each line:
the mode, a tab, the input as hex, a tab, the SHA-256 of the answer (`oracle.cpp` and
`tests/qt_oracle.rs` share the format). The corpus is seeded (the same file every run): strokes of
every length, shape, pressure and width; numbers around rounding ties; texts for LZ-String;
colours; the fixtures of tests/data/drawing and the scenes of the C++ tests; seeded random scenes
of every element kind with every field (hostile values too: numbers as strings, huge and negative
numbers, wrong types, missing keys, duplicate ids, Polish text, polygons with labels, groups,
bindings, pictures with and without files, backdrops) and mutations of them, written as SVG,
`.excalidraw` and `.excalidraw.md` files (compressed, JSON, legacy, CRLF).

Left out on purpose: lone surrogates in a scene's strings (a Rust String cannot hold them: the
Rust port reads them as U+FFFD where Qt keeps the unit) and NaN/Infinity tokens (no JSON).
"""
import base64
import glob
import gzip
import hashlib
import json
import math
import os
import random
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_oracle.txt")
OUT_MODULE = os.path.join(HERE, "..", "qt_oracle_module.txt.gz")
REPO = os.path.join(HERE, "..", "..", "..", "..", "..")
DATA = os.path.join(REPO, "tests", "data", "drawing")
rng = random.Random(20261204)
F = "\x1f"


def fmt(v):
    return repr(v)


def stroke():
    kind = rng.randrange(7)
    n = rng.choice([0, 1, 2, 3, 5, 10, 40, 150])
    pts = []
    x, y = rng.uniform(-500, 500), rng.uniform(-500, 500)
    for i in range(n):
        if kind == 0:
            x += rng.uniform(0, 8); y += rng.uniform(-2, 2)
        elif kind == 1:
            x += 10 if (i // 5) % 2 == 0 else -10; y += 3
        elif kind == 2:
            a = i * 0.3; x = 100 + math.cos(a) * a * 3; y = 100 + math.sin(a) * a * 3
        elif kind == 3:
            pass  # duplicates
        elif kind == 4:
            x += rng.choice([0.001, 0.5, 30, -30]); y += rng.choice([0.001, 0.5, 30, -30])
        elif kind == 5:
            x, y = rng.uniform(-1e6, 1e6), rng.uniform(-1e6, 1e6)
        else:
            x += rng.gauss(0, 3); y += rng.gauss(0, 3)
        p = rng.choice([0.5, rng.random(), 0.0, 1.0, 1.7, -0.3])
        pts.append(f"{fmt(round(x, rng.choice([0, 2, 6])))},{fmt(round(y, 2))},{fmt(p)}")
    if rng.random() < 0.05 and pts:
        pts.insert(rng.randrange(len(pts)), "nan,1,0.5")
    width = rng.choice([1, 2, 4, 0.5, 8, 0, 0.1])
    return F.join([fmt(width), rng.choice("01"), rng.choice("01")] + pts)


def units_hex(units):
    return "".join(f"{u:04x}" for u in units)


def text_units():
    kind = rng.randrange(6)
    n = rng.choice([0, 1, 2, 5, 50, 400])
    if kind == 0:
        s = "".join(rng.choice("abc ") for _ in range(n))
    elif kind == 1:
        s = "".join(rng.choice("Zażółć gęślą jaźń{}\":,[]0123456789") for _ in range(n))
    elif kind == 2:
        s = "".join(rng.choice(["😀", "👍", "🦕", "a"]) for _ in range(n))
    elif kind == 3:
        return [rng.randrange(65536) for _ in range(n)]
    elif kind == 4:
        return [rng.choice([0xD800, 0xDC00, 0xD83D, 0x41, 0xFFFF, 0]) for _ in range(n)]
    else:
        s = '{"type":"excalidraw","version":2,"elements":[' + ",".join(
            '{"id":"s%d","points":[[%d,%d]]}' % (i, i, i * 2) for i in range(n // 10)) + "]}"
    u = s.encode("utf-16-be")
    return [u[i] << 8 | u[i + 1] for i in range(0, len(u), 2)]


B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/="

COLORS = ["#ffffff", "#000000", "#1f2430", "#1e1e1e", "#2f6fdd", "#e03131", "#2f9e44", "#f08c00", "#7048e8",
          "#c9d3e0", "#ffd43b", "#535a6a", "#f8f9fa", "#fff", "#1F2430", " #1f2430 ", "#1f243080", "#1f2430ff",
          "red", "#12", "", "#gggggg", "#1f24", "url(javascript:x)", "#ffffff;fill:red", "#żółć12", "#fff9db",
          "#ffffff80", "#FFFFFF00", "#00000001", "transparent", "#12345", "#868e96", "#1a2a4a", "#dbe4ff",
          "#８８８", "\t#abc\n", "#ABCDEF12"]


def corpus():
    items = []
    for _ in range(700):
        items.append(("outline", stroke()))
    for v in [12.0, 3.14159, 2.5, -0.126, -0.001, 123456.789, 0.005, 0.015, 0.025, 1.005, 2.675, -2.675, 0.125,
              0.375, 1e-7, -1e-7, 1e15, 123.455, 0.0, -0.0, 0.5, -0.5, 1.5, 2.5e-3, 9.995, 99.995]:
        items.append(("number", repr(v)))
    for _ in range(200):
        items.append(("number", repr(round(rng.uniform(-1000, 1000), rng.choice([2, 3, 4, 6])))))
    for _ in range(400):
        items.append(("lz", units_hex(text_units())))
    for _ in range(200):
        s = "".join(rng.choice(B64 + " \n-!ą") for _ in range(rng.randint(0, 40)))
        items.append(("lzd", s + F + str(rng.choice([32 * 1024 * 1024, 5, 0, 100]))))
    for c in COLORS:
        items.append(("color", c))
    for _ in range(150):
        items.append(("color", "#" + "".join(rng.choice("0123456789abcdefABCDEF") for _ in range(rng.choice([3, 6, 8])))))
    return [(m, t.encode("utf-8")) for m, t in items]


# ---- The whole module ------------------------------------------------------------------------

G = "\x1d"  # an edit's arguments
NOW = 1761568000000
m_rng = random.Random(20261205)  # the module's corpus (the rows above keep theirs)

POLISH = ["Zażółć gęślą jaźń", "ąćęłńóśźż", "ĄĆĘŁŃÓŚŹŻ", "Łódź", "Pierwsza linia\nDruga: ąćęłńóśźż", "zdanie z [[linkiem]]",
          "😀 emoji 🦕", "tab\tw tekście", "a\r\nb", "", " ", "<script>&amp;\"'", "x" * 60,
          "długie słowo " * 8, "\n\n", "1+2=3", "日本語のテキスト"]
COLOR_POOL = ["#1f2430", "#1e1e1e", "#e03131", "#2f9e44", "#1971c2", "#f08c00", "#ffffff", "#000", "#ffc9c9",
              "#a5d8ff80", "transparent", "red", "", "#GGGGGG", "url(x)", "#12345"]
FILL_POOL = ["transparent", "#ffc9c9", "#b2f2bb", "#a5d8ff", "#ffec99", "#1f2430", "red", "", "#fff"]
HEADS = [None, "arrow", "triangle", "triangle_outline", "bar", "dot", "circle", "circle_outline", "diamond",
         "diamond_outline", "crowfoot_one", 42, ""]
PNG = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==")
DATA_URLS = ["data:image/png;base64," + base64.b64encode(PNG).decode(), "data:image/jpeg;base64,/9j/4AAQSkZJRg==",
             "data:image/svg+xml;base64,PHN2Zy8+", "data:text/html;base64,PGI+", "http://example.com/a.png",
             "data:image/png;base64,???", "data:image/gif;base64,R0lGODlhAQABAAAAACw="]


def num(lo, hi, decimals=None):
    v = m_rng.uniform(lo, hi)
    if decimals is None:
        decimals = m_rng.choice([0, 0, 0, 1, 2, 2, 3]) if maybe(0.95) else m_rng.choice([6, 12])
    v = round(v, decimals)
    return int(v) if decimals == 0 else v


def hostile_number():
    return m_rng.choice(["NaN", "12", None, True, [], {}, 1e300, -1e300, 2e6, -2e6, 1e-300, -0.0, 0, 123456789012,
                         -5, 3.000000000000001, 0.1 + 0.2])


def maybe(p):
    return m_rng.random() < p


class Scene:
    """A random scene: elements of every kind with every field, hostile values now and then."""

    def __init__(self, hostility=0.05, size=None):
        self.h = hostility
        self.elements = []
        self.files = {}
        self.ids = []
        self.size = size if size is not None else m_rng.choice([0, 1, 2, 3, 4, 6, 8, 12])

    def new_id(self):
        if self.ids and maybe(0.03):
            return m_rng.choice(self.ids)  # a duplicate
        r = m_rng.random()
        if r < 0.05:
            i = ""
        elif r < 0.1:
            i = m_rng.choice(["ż" + str(len(self.ids)), "id z spacją", "x;y"])
        else:
            i = "".join(m_rng.choice("abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ0123456789_-") for _ in
                        range(m_rng.choice([3, 4, 4, 6, 21] if maybe(0.1) else [3, 4])))
        self.ids.append(i)
        return i

    def v(self, value, hostile=None):
        """`value`, or (now and then) a hostile one; the key left out is the caller's `MISSING`."""
        if maybe(self.h):
            return hostile_number() if hostile is None else m_rng.choice(hostile)
        return value

    def base(self, kind, x=None, y=None, w=None, h=None):
        e = {"id": self.new_id(), "type": kind}
        e["x"] = self.v(x if x is not None else num(-400, 800))
        e["y"] = self.v(y if y is not None else num(-300, 600))
        e["width"] = self.v(w if w is not None else num(0, 300))
        e["height"] = self.v(h if h is not None else num(0, 200))
        if maybe(0.7):
            e["angle"] = self.v(m_rng.choice([0, 0, 0, num(-7, 7, 4), math.pi / 2, math.pi, 1e-9]))
        e["strokeColor"] = self.v(m_rng.choice(COLOR_POOL), [7, None, "", "#ZZZ"])
        e["backgroundColor"] = self.v(m_rng.choice(FILL_POOL), [7, None, "#12"])
        e["fillStyle"] = self.v(m_rng.choice(["solid", "hachure", "cross-hatch", "zigzag", "dots"]), [None, 3])
        e["strokeWidth"] = self.v(m_rng.choice([1, 2, 4, 0.5, 1.5, 8]))
        e["strokeStyle"] = self.v(m_rng.choice(["solid", "dashed", "dotted", "wavy"]), [None, 1])
        e["roughness"] = self.v(m_rng.choice([0, 1, 2]))
        e["opacity"] = self.v(m_rng.choice([100, 100, 50, 30, 0, 99.6, 400, -20]))
        e["roundness"] = self.v(m_rng.choice([None, {"type": 3}, {"type": 2}, {"type": 1}, {"type": 3, "value": 32},
                                              {"type": 7}, {}]), ["round", 3, [], {"type": "x"}])
        e["seed"] = self.v(m_rng.randrange(1, 1000) if maybe(0.9) else m_rng.randrange(1, 2 ** 31))
        e["version"] = self.v(m_rng.choice([1, 2, 5, 37, 2 ** 31 - 1]), [None, "3", 2 ** 31, -1, 1.5])
        e["versionNonce"] = self.v(m_rng.randrange(0, 1000) if maybe(0.9) else m_rng.randrange(0, 2 ** 31))
        e["isDeleted"] = maybe(0.04)
        e["groupIds"] = self.v([], ["g", {}, None, [1, "x"]])
        e["frameId"] = None
        e["boundElements"] = self.v(None, ["x", [{}], [{"id": 5}]])
        e["updated"] = self.v(m_rng.choice([NOW, 0, 1, 1700000000000]), [1e30, -1e30, "x"])
        e["link"] = m_rng.choice([None, None, "https://example.com", "[[Notatka]]"])
        e["locked"] = self.v(maybe(0.08), [1, "true", None])
        if maybe(0.3):
            e["index"] = "a" + str(len(self.elements))
        if maybe(0.1):
            e["customData"] = {"own": m_rng.choice([1, "ż", [1, 2]])}
        for key in list(e):
            if key not in ("id", "type") and maybe(self.h / 2):
                del e[key]
        return e

    def points(self, n, spread=80):
        pts = [[0, 0]]
        x = y = 0
        for _ in range(n - 1):
            x = round(x + m_rng.uniform(-spread, spread), m_rng.choice([0, 0, 1, 2, 5]))
            y = round(y + m_rng.uniform(-spread, spread), m_rng.choice([0, 0, 1, 2, 5]))
            pts.append([x, y])
        if maybe(self.h):
            pts[m_rng.randrange(len(pts))] = m_rng.choice([[0], [0, "a"], "x", [1e7, 0], [None, 1], [1, 2, 3]])
        return pts

    def freedraw(self):
        e = self.base("freedraw")
        n = m_rng.choice([1, 2, 3, 5, 12, 30])
        e["points"] = self.points(n, 6)
        if maybe(0.5):
            e["simulatePressure"] = False
            e["pressures"] = [round(m_rng.random(), 3) for _ in range(n + (1 if maybe(0.1) else 0))]
            if maybe(self.h):
                e["pressures"][0] = m_rng.choice([1.7, -0.3, "x", None])
        else:
            e["simulatePressure"] = self.v(True, [None, "yes"])
            e["pressures"] = []
        if maybe(0.3):
            e.setdefault("customData", {})["brulionTool"] = m_rng.choice(["highlighter", "pen", 5])
        e["lastCommittedPoint"] = None
        return e

    def linear(self, kind):
        e = self.base(kind)
        n = m_rng.choice([2, 2, 3, 4, 6])
        e["points"] = self.points(n)
        if maybe(0.15):  # a polygon: closed
            e["points"].append(list(e["points"][0]))
            e["polygon"] = True
        e["startArrowhead"] = self.v(m_rng.choice(HEADS))
        e["endArrowhead"] = self.v(m_rng.choice(HEADS) if kind == "arrow" else None)
        e["startBinding"] = None
        e["endBinding"] = None
        e["elbowed"] = maybe(0.1) if kind == "arrow" else False
        e["lastCommittedPoint"] = None
        return e

    def text(self, container=None):
        e = self.base("text")
        t = m_rng.choice(POLISH)
        e["text"] = self.v(t, [5, None, ["a"]])
        if maybe(0.3):
            e["originalText"] = self.v(m_rng.choice([t, t + " więcej", ""]))
        e["fontSize"] = self.v(m_rng.choice([20, 16, 28, 36, 8, 0.5, 2000]))
        e["fontFamily"] = self.v(m_rng.choice([1, 2, 3, 5, 6, 7, 8, 9, 0, 99]))
        e["lineHeight"] = self.v(m_rng.choice([1.25, 1.15, 1.2, 0.01, 7, 1.35]))
        e["textAlign"] = self.v(m_rng.choice(["left", "center", "right", "justify"]))
        e["verticalAlign"] = self.v(m_rng.choice(["top", "middle", "bottom", "x"]))
        e["containerId"] = container
        e["autoResize"] = self.v(maybe(0.8), [None, 0])
        if maybe(0.2):
            e["baseline"] = 18
        return e

    def image(self):
        e = self.base("image")
        r = m_rng.random()
        if r < 0.6:
            fid = hashlib.sha1(str(m_rng.random()).encode()).hexdigest()
            if maybe(0.8):
                self.files[fid] = {"mimeType": "image/png", "id": fid, "dataURL": m_rng.choice(DATA_URLS),
                                   "created": NOW}
        elif r < 0.8:
            fid = "brak-pliku"
        else:
            fid = self.v(None, [5, ""])
        e["fileId"] = fid
        e["status"] = "saved"
        e["scale"] = self.v(m_rng.choice([[1, 1], [-1, 1], [1, -1], [-1, -1]]), [[1], "x", [None, -1], [-2, 0.5]])
        e["crop"] = None
        return e

    def foreign(self):
        e = self.base(m_rng.choice(["frame", "embeddable", "iframe", "magicframe", "mermaid", "laser"]))
        if e["type"] == "frame":
            e["name"] = m_rng.choice([None, "Ramka ż"])
        return e

    def add(self, e):
        self.elements.append(e)
        return e

    def label(self, shape):
        t = self.text(container=shape["id"])
        t["x"] = shape.get("x", 0) if isinstance(shape.get("x"), (int, float)) else 0
        t["y"] = shape.get("y", 0) if isinstance(shape.get("y"), (int, float)) else 0
        t["textAlign"] = "center"
        t["verticalAlign"] = "middle"
        shape["boundElements"] = (shape.get("boundElements") if isinstance(shape.get("boundElements"), list) else [])
        shape["boundElements"].append({"id": t["id"], "type": "text"})
        return t

    def polygon_label(self, poly):
        t = self.text()
        group = "brulion-label-" + poly["id"] if maybe(0.8) else "inny-" + str(m_rng.randrange(99))
        outer = [m_rng.choice(["G1", "G2"])] if maybe(0.3) else []
        poly["groupIds"] = [group] + outer
        t["groupIds"] = [group] + outer
        t["containerId"] = None
        t["customData"] = {"brulionLabel": True}
        if maybe(0.2):
            t["customData"]["brulionLabel"] = m_rng.choice([False, 1])
        return t

    def build(self):
        kinds = ["freedraw", "rectangle", "ellipse", "diamond", "line", "arrow", "text", "image", "foreign"]
        weights = [3, 3, 2, 2, 2, 2, 2, 1, 0.5]
        shapes = []
        for _ in range(self.size):
            k = m_rng.choices(kinds, weights)[0]
            if k == "freedraw":
                e = self.freedraw()
            elif k in ("line", "arrow"):
                e = self.linear(k)
                if e.get("polygon") and maybe(0.5):
                    self.add(e)
                    self.add(self.polygon_label(e))
                    continue
            elif k == "text":
                e = self.text()
            elif k == "image":
                e = self.image()
            elif k == "foreign":
                e = self.foreign()
            else:
                e = self.base(k)
                shapes.append(e)
            self.add(e)
            if k in ("rectangle", "ellipse", "diamond") and maybe(0.3):
                self.add(self.label(e))
        # Bindings and groups.
        for e in self.elements:
            if e["type"] == "arrow" and shapes and maybe(0.5):
                s = m_rng.choice(shapes)
                which = m_rng.choice(["startBinding", "endBinding"])
                e[which] = {"elementId": s["id"], "focus": 0, "gap": 1}
                if maybe(0.8):
                    s["boundElements"] = (s.get("boundElements") if isinstance(s.get("boundElements"), list) else [])
                    s["boundElements"].append({"id": e["id"], "type": "arrow"})
        if len(self.elements) > 1 and maybe(0.4):
            g = m_rng.choice(["grupa1", "ż-grupa", "g2"])
            for e in m_rng.sample(self.elements, m_rng.randint(2, len(self.elements))):
                if isinstance(e.get("groupIds"), list):
                    e["groupIds"] = e["groupIds"] + [g]
        if self.elements and maybe(0.08):
            self.elements.insert(0, backdrop_element(self))
        if maybe(0.1):
            m_rng.shuffle(self.elements)
        return self.scene()

    def scene(self):
        s = {"type": "excalidraw", "version": 2, "source": m_rng.choice(["https://excalidraw.com",
                                                                         "https://github.com/janusz-bit/brulion"]),
             "elements": self.elements}
        app = {"viewBackgroundColor": m_rng.choice(["#ffffff", "#fff9db", "#1e1e1e", "#121212", "red", "", 5]),
               "gridSize": m_rng.choice([None, 20])}
        if maybe(0.5):
            app["brulionBackground"] = m_rng.choice(["plain", "lines", "grid", "kropki", 3])
        if maybe(0.5):
            app["brulionTheme"] = m_rng.choice(["light", "dark", "auto", "", "nocny"])
        if maybe(0.9):
            s["appState"] = app
        if self.files or maybe(0.5):
            s["files"] = dict(self.files)
            if maybe(0.1):
                s["files"]["nieużywany"] = {"mimeType": "image/png", "id": "nieużywany", "dataURL": DATA_URLS[0]}
        if maybe(0.1):
            s["custom"] = {"ąę": [1, 2.5, None, "x"]}
        if maybe(self.h):
            s = m_rng.choice([{"type": "excalidraw", "elements": {}}, {"type": "excalidraw"}, {"type": "inny"},
                              {"type": "excalidraw", "elements": [1, "a", None, []]}, [s], s])
        return s


def backdrop_element(sc, page=None, path=None):
    fid = hashlib.sha1(str(m_rng.random()).encode()).hexdigest()
    sc.files[fid] = {"mimeType": "image/png", "id": fid, "dataURL": DATA_URLS[0], "created": NOW}
    marker = {"path": path if path is not None else m_rng.choice(
        ["Załączniki/Fizyka – wykład 3.pdf", "slajd.png", "/etc/passwd", "C:/x.pdf", "../poza.pdf", "a/../b.pdf",
         "ok\x01.pdf", "", 5]),
              "page": page if page is not None else m_rng.choice([0, 1, 3, 100000, 100001, -1, 2.5, "3", None])}
    custom = {"brulionBackdrop": m_rng.choice([marker, marker, marker, "x", None, [marker]])}
    e = {"id": sc.new_id(), "type": "image", "x": 0, "y": 0, "width": 1200, "height": 675, "angle": 0,
         "strokeColor": "transparent", "backgroundColor": "transparent", "fillStyle": "solid", "strokeWidth": 1,
         "strokeStyle": "solid", "roughness": 0, "opacity": 100, "groupIds": [], "frameId": None, "roundness": None,
         "seed": 7, "version": 3, "versionNonce": 11, "isDeleted": False, "boundElements": None, "updated": NOW,
         "link": None, "locked": maybe(0.85), "fileId": fid, "status": "saved", "scale": [1, 1], "crop": None,
         "customData": custom}
    return e


def dumps(scene):
    return json.dumps(scene, ensure_ascii=maybe(0.2), separators=(",", ":") if maybe(0.7) else (", ", ": "))


def cpp_literals():
    """The JSON the C++ tests write as raw strings: scenes, and elements put into one."""
    out = []
    for path in sorted(glob.glob(os.path.join(REPO, "tests", "core", "drawing", "tst_drawing*.cpp"))):
        src = open(path, encoding="utf-8").read()
        for lit in re.findall(r'R"\((.*?)\)"', src, re.S):
            try:
                v = json.loads(lit)
            except ValueError:
                continue
            if isinstance(v, dict) and v.get("type") in ("excalidraw", "excalidraw/clipboard"):
                out.append(json.dumps(v, ensure_ascii=False, separators=(",", ":")))
            elif isinstance(v, dict):
                out.append(json.dumps({"type": "excalidraw", "elements": [v]}, ensure_ascii=False))
    return out


def fixtures():
    return {os.path.basename(p): open(p, "rb").read() for p in sorted(glob.glob(os.path.join(DATA, "*")))
            if os.path.isfile(p) and not p.endswith(".py")}


def run(oracle, items):
    data = "".join(f"{mode} {inp.hex()}\n" for mode, inp in items).encode()
    lines = subprocess.run([oracle], input=data, capture_output=True, check=True).stdout.decode().splitlines()
    assert len(lines) == len(items), (len(lines), len(items))
    return [bytes.fromhex(line) for line in lines]


def md_file(scene, encoding, oracle_lz, crlf=False, texts=True, r=None):
    """An Obsidian Excalidraw plugin file of `scene` ("json", "compressed" or "legacy"); its layout
    from `r` (the versions of one file of a merge share it)."""
    r = r or m_rng
    lines = ["---", "", "excalidraw-plugin: " + r.choice(["parsed", "raw", "'parsed'"]), "tags: [excalidraw]", "",
             "---", "==⚠  Switch to EXCALIDRAW VIEW in the MORE OPTIONS menu of this document. ⚠==", "",
             r.choice(["Notatka z tyłu: Zażółć gęślą jaźń", "", "# Nagłówek\n\n- lista"]), "", "# Excalidraw Data",
             ""]
    if encoding == "legacy":
        lines = ["---", "excalidraw-plugin: parsed", "---", "# Text Elements", "# Drawing",
                 json.dumps(scene, ensure_ascii=False, separators=(",", ":")), ""]
    else:
        lines.append("## Text Elements")
        if texts and isinstance(scene, dict) and isinstance(scene.get("elements"), list):
            for e in scene["elements"]:
                if isinstance(e, dict) and e.get("type") == "text" and isinstance(e.get("text"), str) and r.random() < 0.8:
                    raw = e["text"] if r.random() < 0.7 else "[[Link]] " + e["text"]
                    lines.append(f"{raw} ^{e.get('id')}")
                    lines.append("")
        if r.random() < 0.3:
            lines += ["## Element Links", "Rr5Kd9mq: [[Plan ogrodu]]", ""]
        if r.random() < 0.3:
            lines += ["## Embedded Files", "a1b2c3d4e5f60718: [[Pasted Image 20261028143205.png|alias]]",
                      "b2: [[Obraz ż.png#nagłówek]]", "c3: $$x^2$$", "d4: https://example.com/a.png", ""]
        lines.append("%%")
        lines.append("## Drawing")
        if encoding == "json":
            lines.append("```json")
            lines += json.dumps(scene, ensure_ascii=False, indent="\t").split("\n")
            lines.append("```")
        else:
            lines.append("```compressed-json")
            b64 = oracle_lz(json.dumps(scene, ensure_ascii=False, separators=(",", ":")))
            for i in range(0, len(b64), 256):
                lines.append(b64[i:i + 256])
                lines.append("")
            lines.append("```")
        lines.append("%%")
        lines.append("")
    text = "\n".join(lines)
    if crlf:
        text = text.replace("\n", "\r\n")
    return text.encode("utf-8")


def mutate(scene):
    """Another version of a scene (ours or theirs of a merge): elements changed, added, deleted,
    reordered, its paper changed."""
    s = json.loads(json.dumps(scene))
    if not isinstance(s, dict) or not isinstance(s.get("elements"), list):
        return s
    els = s["elements"]
    for e in list(els):
        if not isinstance(e, dict):
            continue
        r = m_rng.random()
        if r < 0.2:
            e["version"] = (e["version"] if isinstance(e.get("version"), int) else 1) + m_rng.choice([1, 2])
            e["versionNonce"] = m_rng.randrange(2 ** 31)
            if isinstance(e.get("x"), (int, float)):
                e["x"] = e["x"] + 10
            e["strokeColor"] = m_rng.choice(COLOR_POOL)
        elif r < 0.3:
            els.remove(e)
        elif r < 0.35:
            e["isDeleted"] = True
            e["version"] = (e["version"] if isinstance(e.get("version"), int) else 1) + 1
    sc = Scene(0.02, size=m_rng.choice([0, 0, 1, 2]))
    sc.build()
    els += sc.elements
    if maybe(0.2):
        m_rng.shuffle(els)
    if maybe(0.2):
        s.setdefault("appState", {})["viewBackgroundColor"] = m_rng.choice(["#fff9db", "#ffffff"])
    if maybe(0.2):
        s.setdefault("appState", {})["brulionBackground"] = m_rng.choice(["lines", "grid"])
    if maybe(0.1):
        s.setdefault("appState", {})["brulionTheme"] = m_rng.choice(["light", "dark"])
    return s


def ids_of(scene):
    if isinstance(scene, dict) and isinstance(scene.get("elements"), list):
        return [e.get("id") for e in scene["elements"] if isinstance(e, dict) and isinstance(e.get("id"), str)
                and "," not in e.get("id")]
    return []


def pick_ids(scene, extra=True):
    ids = ids_of(scene)
    out = m_rng.sample(ids, m_rng.randint(0, len(ids))) if ids else []
    if extra and maybe(0.1):
        out.append("nie-ma")
    return ",".join(out)


def enc(data):
    """A field of bytes (oracle.cpp's bytesOf()): "t" and the bytes when they are UTF-8 without the
    separators, else "h" and their hex."""
    try:
        data.decode("utf-8")
        if not any(c in data for c in b"\x1d\x1e\x1f"):
            return "t" + data.decode("utf-8")
    except UnicodeDecodeError:
        pass
    return "h" + data.hex()


def loads_or_none(text):
    try:
        return json.loads(text)
    except ValueError:
        return None


def fnum(v):
    return repr(v)


def edit_ops(scene, n):
    ops = []
    for _ in range(n):
        ids = pick_ids(scene)
        k = m_rng.choice(["move", "dup", "del", "recolor", "reorder", "shape", "poly", "text", "settext", "label",
                          "frame", "resize", "rotate", "flip", "style", "group", "ungroup", "align", "distribute",
                          "closure", "props", "wrap", "measure", "diff", "shape", "text", "style", "move"])
        c = lambda: fnum(num(-300, 300))
        if k == "move":
            a = [ids, c(), c()]
        elif k == "dup":
            a = [ids, fnum(m_rng.choice([10, 0, -5.5])), fnum(m_rng.choice([10, 0, 2e6]))]
        elif k == "del":
            a = [ids]
        elif k == "recolor":
            a = [ids, m_rng.choice(COLOR_POOL)]
        elif k == "reorder":
            a = [ids, str(m_rng.randrange(4))]
        elif k in ("shape", "poly"):
            t = str(m_rng.choice([1, 2, 3, 4, 5, 1, 0, 6, 7])) if k == "shape" else str(m_rng.randrange(11))
            a = [t, c(), c(), c(), c(), m_rng.choice("01"), m_rng.choice(COLOR_POOL), fnum(m_rng.choice([1, 2, 4, 0.5])),
                 m_rng.choice("01")]
            if maybe(0.05):
                a[3] = fnum(m_rng.choice([5e6, -5e6, 1e300]))
        elif k == "text":
            a = [c(), c(), m_rng.choice(POLISH), m_rng.choice(COLOR_POOL), fnum(m_rng.choice([20, 16, 36, 0, 5000])),
                 str(m_rng.choice([1, 2, 3, 5, 8]))]
        elif k == "settext":
            a = [m_rng.choice(ids_of(scene) + ["n1", "n2", "nie-ma"]), m_rng.choice(POLISH)]
        elif k == "label":
            a = [m_rng.choice(ids_of(scene) + ["n1", "nie-ma"]), m_rng.choice(POLISH), m_rng.choice(COLOR_POOL),
                 fnum(m_rng.choice([20, 16, 28])), str(m_rng.choice([1, 2, 5]))]
        elif k == "frame":
            a = [c(), c(), fnum(num(0, 300)), fnum(num(0, 300)), str(m_rng.randrange(8)), c(), c(),
                 m_rng.choice("01"), fnum(m_rng.choice([1, 8, 0]))]
        elif k == "resize":
            a = [ids, c(), c(), fnum(num(0, 300)), fnum(num(0, 300)), c(), c(), fnum(num(-50, 300)),
                 fnum(num(-50, 300)), fnum(m_rng.choice([0, 0, 0.5, -1.2]))]
        elif k == "rotate":
            a = [ids, c(), c(), fnum(m_rng.choice([0.5, math.pi, -math.pi / 2, 1e-12, 7.0]))]
        elif k == "flip":
            a = [ids, m_rng.choice("01"), c(), c()]
        elif k == "style":
            a = [ids, str(m_rng.randrange(1, 512)), m_rng.choice(FILL_POOL), str(m_rng.randrange(4)),
                 str(m_rng.choice([0, 1, 2, 3, 4, -1])), str(m_rng.randrange(3)), str(m_rng.choice([0, 30, 100, 150, -5])),
                 m_rng.choice("01"), fnum(m_rng.choice([16, 20, 28, 36, 0.5, 5000])), str(m_rng.randrange(11)),
                 str(m_rng.randrange(11))]
        elif k in ("group", "ungroup", "closure", "props"):
            a = [ids]
        elif k == "align":
            a = [ids, str(m_rng.randrange(6))]
        elif k == "distribute":
            a = [ids, m_rng.choice("01")]
        elif k == "wrap":
            a = [m_rng.choice(POLISH) + " " + m_rng.choice(POLISH), fnum(m_rng.choice([0, 30, 50.5, 100, 400, -1])),
                 str(m_rng.choice([1, 2, 3])), fnum(m_rng.choice([20, 16, 8]))]
        elif k == "measure":
            a = [m_rng.choice(POLISH), str(m_rng.choice([1, 2, 3])), fnum(m_rng.choice([20, 16, 0])),
                 fnum(m_rng.choice([1.25, 1.15, 0]))]
        else:  # diff
            a = [m_rng.choice("01")]
        ops.append(G.join([k] + a))
    return ops


def special_scenes():
    """Hand-made scenes for what random ones rarely reach: the drawing's hatch line budget, every
    arrowhead on short and long segments, text in every alignment rotated, highlighters, elbow
    arrows, polygons with labels, pictures flipped."""
    out = []
    hatched = [{"type": m_rng.choice(["rectangle", "ellipse", "diamond"]), "id": f"h{i}", "x": i * 50, "y": 0,
                "width": 2000, "height": 2000, "backgroundColor": "#ffc9c9",
                "fillStyle": m_rng.choice(["hachure", "cross-hatch", "zigzag"]), "strokeWidth": 1,
                "angle": m_rng.choice([0, 0.3])} for i in range(105)]
    out.append({"type": "excalidraw", "elements": hatched})
    heads = [h for h in HEADS if isinstance(h, str)] + [None]
    arrows = []
    for i, (a, b) in enumerate((a, b) for a in heads for b in heads[::3]):
        length = [0.5, 3, 40, 300][i % 4]
        arrows.append({"type": "arrow", "id": f"a{i}", "x": (i % 10) * 80, "y": (i // 10) * 60,
                       "points": [[0, 0], [length / 2, length / 3], [length, 0]] if i % 3 else [[0, 0], [length, 0]],
                       "startArrowhead": a, "endArrowhead": b, "strokeWidth": [1, 2, 4, 0.5][i % 4],
                       "roundness": {"type": 2} if i % 2 else None})
    out.append({"type": "excalidraw", "elements": arrows})
    texts = []
    for i, (h, v) in enumerate((h, v) for h in ["left", "center", "right"] for v in ["top", "middle", "bottom"]):
        texts.append({"type": "text", "id": f"t{i}", "x": i * 40, "y": i * 30, "width": 120, "height": 50,
                      "text": "Zażółć\ngęślą\r\njaźń", "textAlign": h, "verticalAlign": v, "angle": i * 0.7,
                      "fontFamily": i % 4 + 1, "fontSize": 12 + i})
    out.append({"type": "excalidraw", "elements": texts, "appState": {"brulionTheme": "dark"}})
    pens = [{"type": "freedraw", "id": f"f{i}", "x": i * 30, "y": 0, "points": [[0, 0], [5, 9], [11, 4], [20, 20]],
             "strokeColor": ["#ffd43b", "#1e1e1e", "#e03131"][i % 3], "opacity": [30, 100, 60][i % 3],
             "customData": {"brulionTool": "highlighter" if i % 2 else "pen"}, "simulatePressure": i % 3 != 0,
             "pressures": [0.1, 0.5, 0.9, 0.3], "backgroundColor": "#a5d8ff" if i % 4 == 0 else "transparent"}
            for i in range(8)]
    out.append({"type": "excalidraw", "elements": pens, "appState": {"brulionTheme": "dark",
                                                                      "viewBackgroundColor": "#fff9db",
                                                                      "brulionBackground": "lines"}})
    out.append({"type": "excalidraw", "elements": [
        {"type": "arrow", "id": "e1", "x": 0, "y": 0, "points": [[0, 0], [0, 50], [80, 50], [80, 100]], "elbowed": True,
         "endArrowhead": "triangle", "startBinding": {"elementId": "r1"}, "endBinding": {"elementId": "r2"}},
        {"type": "rectangle", "id": "r1", "x": -20, "y": -40, "width": 40, "height": 40,
         "boundElements": [{"id": "e1", "type": "arrow"}, {"id": "l1", "type": "text"}]},
        {"type": "text", "id": "l1", "x": -20, "y": -30, "width": 40, "height": 20, "text": "Etykieta ą",
         "containerId": "r1", "textAlign": "center", "verticalAlign": "middle"},
        {"type": "diamond", "id": "r2", "x": 60, "y": 100, "width": 40, "height": 40, "angle": 0.5,
         "boundElements": [{"id": "e1", "type": "arrow"}]},
        {"type": "line", "id": "p1", "x": 200, "y": 0, "points": [[0, 0], [60, 0], [30, 50], [0, 0]], "polygon": True,
         "backgroundColor": "#b2f2bb", "fillStyle": "hachure", "groupIds": ["brulion-label-p1", "G"]},
        {"type": "text", "id": "pl", "x": 210, "y": 10, "width": 40, "height": 20, "text": "w trójkącie",
         "groupIds": ["brulion-label-p1", "G"], "customData": {"brulionLabel": True}},
        {"type": "image", "id": "i1", "x": 0, "y": 200, "width": 64, "height": 32, "fileId": "f1", "scale": [-1, -1],
         "angle": 1},
    ], "files": {"f1": {"id": "f1", "mimeType": "image/png", "dataURL": DATA_URLS[0]}}})
    return [json.dumps(x, ensure_ascii=False) for x in out]


SPECIAL = []


def scene_corpus():
    SPECIAL[:] = special_scenes()
    out = list(SPECIAL)
    for lit in cpp_literals():
        out.append(lit)
    for name, data in fixtures().items():
        if name.endswith(".excalidraw"):
            out.append(data.decode("utf-8"))
    for _ in range(700):
        out.append(dumps(Scene(m_rng.choice([0, 0.02, 0.05, 0.15, 0.3])).build()))
    for _ in range(120):
        out.append(dumps(mutate(Scene(0.03).build())))
    # Number tokens Python does not write: beyond double, denormal, huge integers, exponents.
    # (Beyond double the scene is no JSON to Qt: only now and then.)
    tokens = ["1E2", "4.9e-324", "123456789012345678901234567890", "-0", "0.0e0", "9007199254740993",
              "-9223372036854775809", "2147483648", "-2147483649", "1.0000000000000002", "1e15", "0.5e1"]
    for _ in range(120):
        text = dumps(Scene(0.02).build())
        choice = tokens + (["1e400", "-1e400", "1e-400"] if maybe(0.15) else [])
        text = re.sub(r'(?<=":)(-?\d+(?:\.\d+)?)(?=[,}])',
                      lambda m: m_rng.choice(choice) if maybe(0.15) else m.group(1), text)
        out.append(text)
    out += ["", "{", "[]", "null", '{"type":"excalidraw","elements":[]}', '{"type":"excalidraw"}',
            '{"type":"excalidraw","elements":"x"}', '{"type":"excalidraw","elements":[{"type":"rectangle"}]}',
            '{"type":"excalidraw","elements":[],"appState":{"viewBackgroundColor":"#121212","brulionTheme":"dark"}}',
            '{"type":"Excalidraw","elements":[]}', '\ufeff{"type":"excalidraw","elements":[]}',
            '{"type":"excalidraw","elements":[' + ",".join(['[0,0]'] * 50) + ']}']
    return out


def module_corpus(oracle):
    helper = lambda mode, inputs: run(oracle, [(mode, x) for x in inputs])
    lz = lambda text: helper("lzc", [text.encode()])[0].decode()
    items = []
    scenes = scene_corpus()
    fx = fixtures()
    # Scenes in the fixtures' SVGs.
    svgs = {n: d for n, d in fx.items() if n.endswith(".svg")}
    for n, scene in zip(svgs, helper("svgscene", [d.hex().encode() for d in svgs.values()])):
        if scene:
            scenes.append(scene.decode("utf-8"))

    # scene (the other modes name these scenes by number: "@<n>")
    index = {}
    for i, s in enumerate(scenes):
        items.append(("scene", s.encode()))
        index.setdefault(s, i)
    ref = lambda s: "@" + str(index[s])

    # payload: base64 of payloads, SVGs with broken ones.
    small = [s for s in scenes if len(s) < 2500]
    for s in m_rng.sample(small, 40):
        svg = helper("mksvg", [s.encode()])[0]
        b64 = re.search(rb"payload-start -->(.*?)<!--", svg, re.S)
        b = b64.group(1) if b64 else b""
        for variant in [b, b[:len(b) // 2], b.replace(b"A", b"*", 1), b" \n" + b + b"\n", base64.b64encode(s.encode())]:
            items.append(("payload", (enc(variant) + F + str(m_rng.choice([1, 2, 3]))).encode()))
        broken = svg.replace(b"payload-start -->", b"payload-start -->@@", 1)
        items.append(("payload", (enc(broken) + F + "2").encode()))
        items.append(("payload", ("s" + ref(s) + F + "2").encode()))
    for data in list(svgs.values()) + [b"", b"x", b"\x78\x9c\x03\x00\x00\x00\x00\x01", bytes(range(256))]:
        items.append(("payload", (enc(data) + F + "1").encode()))

    # svg
    pictures = ["data:image/png;base64," + base64.b64encode(PNG).decode(), "data:text/html,<b>", "", "javascript:x"]
    for s in m_rng.sample(scenes, 350):
        items.append(("svg", (ref(s) + F + m_rng.choice(pictures)).encode()))
    for s in SPECIAL:
        items.append(("svg", (ref(s) + F + pictures[0]).encode()))
        items.append(("geometry", F.join([ref(s), "0,0;10,10;100,100;-50,20;30,10", "3", "-10,-10;900,-10;900,900",
                                          "0,0;500,500;20,0", "2000"]).encode()))
        items.append(("edit", F.join([ref(s), str(NOW)] + edit_ops(json.loads(s), 8)).encode()))
    for _ in range(100):  # backdrops
        sc = Scene(0.02, size=m_rng.choice([0, 1, 3]))
        sc.build()
        sc.elements.insert(0, backdrop_element(sc))
        items.append(("svg", (dumps(sc.scene()) + F + m_rng.choice(pictures)).encode()))

    # files
    files = [enc(d) for d in fx.values()]
    for s in m_rng.sample(scenes, 150):
        files.append("s" + ref(s))
        files.append("e" + ref(s))
    md_scenes = [v for v in map(loads_or_none, m_rng.sample(scenes, 220)) if v is not None]
    md_files = []
    for i, sc in enumerate(md_scenes):
        encoding = ["json", "compressed", "legacy"][i % 3] if i % 7 else "json"
        md_files.append(md_file(sc, encoding, lz, crlf=(i % 5 == 0)))
    files += [enc(d) for d in md_files]
    garbage = [b"", b"{", b"---\n", b"---\nexcalidraw-plugin: parsed\n---\n", b"\xef\xbb\xbf  {\"type\":\"excalidraw\"}",
               b"<svg/>", b"<svg><!-- payload-type:application/vnd.excalidraw+json --></svg>", bytes(range(256)),
               "# Notatka\nZażółć".encode(), b"\x89PNG\r\n\x1a\n" + PNG,
               b"---\r\nexcalidraw-plugin: raw\r\n---\r\n## Drawing\r\n```json\r\n{}\r\n```\r\n",
               b"---\nexcalidraw-plugin: parsed\n---\n## Drawing\n```compressed-json\n@@@\n```\n"]
    files += [enc(d) for d in garbage]
    for data in files:
        items.append(("file", (data + F + str(NOW)).encode()))

    # stringify
    for s in m_rng.sample(scenes, 80):
        items.append(("stringify", ("t" + ref(s)).encode()))
    for j in ['[]', '{}', '[[],{},[1,[2,[3]]]]', '{"a":{"b":[]},"ą":null,"x":1e300,"y":-0.0,"z":"\\u0001\\"\\\\"}',
              '[1.5, 2, 3.25e-7, true, false, null, "Zażółć"]', 'x', '']:
        items.append(("stringify", ("t" + j).encode()))

    # geometry
    for _ in range(380):
        sc = Scene(m_rng.choice([0, 0.03, 0.1]), size=m_rng.choice([1, 1, 2, 3]))
        s = dumps(sc.build())
        pts = ";".join(f"{num(-400, 800)},{num(-300, 600)}" for _ in range(m_rng.choice([3, 8, 20])))
        lasso = ";".join(f"{num(-500, 900)},{num(-400, 700)}" for _ in range(m_rng.choice([0, 2, 3, 5, 9])))
        seg = ";".join(f"{num(-400, 800)},{num(-300, 600)}" for _ in range(m_rng.choice([2, 4])))
        items.append(("geometry", F.join([s, pts, fnum(m_rng.choice([0, 1, 4, 10, 30])), lasso, seg,
                                          str(m_rng.choice([2000, 0, 3, 50, -1]))]).encode()))
    for s in m_rng.sample(scenes, 120):
        items.append(("geometry", F.join([ref(s), "0,0;10,10;100,100;-50,20", "5", "-1000,-1000;2000,-1000;2000,2000",
                                          "0,0;500,500", "2000"]).encode()))
    for _ in range(400):
        pts = ";".join(f"{num(-200, 200)},{num(-200, 200)}" for _ in range(4))
        poly = ";".join(f"{num(-200, 200)},{num(-200, 200)}" for _ in range(m_rng.choice([0, 1, 2, 3, 5, 8])))
        if maybe(0.1):
            pts = "5,5;5,5;0,0;0,0"
        items.append(("geo", F.join([str(m_rng.randrange(11)), pts, fnum(m_rng.choice([1, 2, 4, 0.5, 0, 16])),
                                     fnum(m_rng.choice([0.5, 0.1, 2, 0])), poly]).encode()))

    # edit
    for _ in range(850):
        raw = Scene(m_rng.choice([0, 0, 0.02, 0.05]), size=m_rng.choice([1, 2, 3, 4, 6])).build()
        s = dumps(raw)
        ops = edit_ops(raw, m_rng.choice([1, 2, 3, 5, 8]))
        items.append(("edit", F.join([s, str(NOW)] + ops).encode()))
    for lit in cpp_literals():
        raw = json.loads(lit)
        items.append(("edit", F.join([lit, str(NOW)] + edit_ops(raw, 6)).encode()))

    # exmd: plugin files, edited and written back
    exmd = [d for n, d in fx.items() if n.endswith(".excalidraw.md")] + md_files[:150]
    for sc in m_rng.sample(md_scenes, 60):
        exmd.append(md_file(sc, m_rng.choice(["json", "compressed"]), lz, crlf=maybe(0.5)))
    for data in exmd:
        # The ids the edits name: the scene's (JSON) and the text entries' (any encoding).
        found = re.findall(rb'"id":\s*"([A-Za-z0-9_\-]+)"', data) + re.findall(rb" \^([A-Za-z0-9_\-]+)", data)
        fake = {"elements": [{"id": i.decode()} for i in dict.fromkeys(found)][:12]}
        for _ in range(m_rng.choice([1, 2])):
            ops = edit_ops(fake, m_rng.choice([0, 1, 2, 4]))
            items.append(("exmd", F.join([enc(data), str(NOW)] + ops).encode()))

    # merge
    for _ in range(350):
        base = Scene(m_rng.choice([0, 0.02, 0.05])).build()
        ours, theirs = mutate(base), mutate(base)
        b = dumps(base) if maybe(0.75) else ""
        items.append(("merge", F.join([b, dumps(ours), dumps(theirs)]).encode()))
    for _ in range(50):  # unrelated scenes, backdrops on both sides
        a, b2 = Scene(0.02).build(), Scene(0.02).build()
        for sc in (a, b2):
            if isinstance(sc, dict) and isinstance(sc.get("elements"), list) and maybe(0.5):
                tmp = Scene(0)
                sc["elements"].insert(0, backdrop_element(tmp))
                sc.setdefault("files", {}).update(tmp.files)
        items.append(("merge", F.join([m_rng.choice(["", dumps(a)]), dumps(a), dumps(b2)]).encode()))

    # mergefiles: each format
    for i in range(240):
        base = Scene(m_rng.choice([0, 0, 0.02]), size=m_rng.choice([0, 1, 2, 3, 4, 6])).build()
        layout = m_rng.randrange(1 << 30)
        if not isinstance(base, dict) or not isinstance(base.get("elements"), list):
            base = {"type": "excalidraw", "elements": []}
        ours, theirs = mutate(base), mutate(base)
        fmt_ = ["svg", "excalidraw", "json", "compressed", "mixed"][i % 5]

        def write(sc, f=fmt_):
            js = json.dumps(sc, ensure_ascii=False, separators=(",", ":"))
            if f == "svg":
                return "s" + js
            if f == "excalidraw":
                return "e" + js
            seed = layout if maybe(0.85) else layout + 1  # now and then the notes around differ
            return enc(md_file(sc, f, lz, crlf=(i % 4 == 0), r=random.Random(seed)))

        if fmt_ == "mixed":
            fb, fl, fr = write(base, "svg"), write(ours, "json"), write(theirs, "excalidraw")
        else:
            fb, fl, fr = write(base), write(ours), write(theirs)
        if maybe(0.05):
            fr = "tgarbage"
        if maybe(0.05):
            fb = "t"
        items.append(("mergefiles", F.join([fb, fl, fr, str(NOW)]).encode()))

    # clipboard
    clip_texts = [b"", b"zwykly tekst", b'{"type":"excalidraw/clipboard","elements":[]}',
                  b'{"type":"excalidraw-api/clipboard","elements":[{"type":"rectangle","x":0,"y":0,"width":5,"height":5,"id":"r"}]}',
                  b'{"type":"excalidraw/clipboard","elements":[{"type":"frame","x":0,"y":0}],"files":{}}',
                  b"  \n{\"type\":\"excalidraw\",\"elements\":\"x\"}"]
    for _ in range(300):
        raw = Scene(m_rng.choice([0, 0.02, 0.05]), size=m_rng.choice([1, 2, 3, 5])).build()
        other = m_rng.choice(clip_texts + [dumps(Scene(0.03).build()).encode()])
        at = [fnum(num(-500, 500)), fnum(num(-500, 500))]
        if maybe(0.05):
            at[0] = m_rng.choice(["nan", "inf", "5e6"])
        items.append(("clipboard", F.join([dumps(raw), pick_ids(raw)] + at + [enc(other)]).encode()))

    # backdrop
    images = [(PNG, "image/png", 1, 1), (PNG, "image/png", 2400, 1350), (PNG, "image/jpeg", 849, 1200),
              (b"", "image/png", 10, 10), (PNG, "image/bmp", 10, 10), (PNG, "image/png", 0, 10),
              (PNG, "image/webp", 1200, 1200), (b"GIF89a", "image/gif", 3, 7), (PNG, "image/png", -5, 3)]
    for _ in range(260):
        sc = Scene(0.02, size=m_rng.choice([0, 1, 2]))
        sc.build()
        if maybe(0.6):
            sc.elements.insert(0, backdrop_element(sc))
        img = m_rng.choice(images)
        src = [m_rng.choice(["Załączniki/Fizyka – wykład 3.pdf", "slajd.png", "/abs.pdf", "../x.pdf", ""]),
               str(m_rng.choice([0, 1, 3, 100000, 100001, -2]))]
        items.append(("backdrop", F.join([dumps(sc.scene()), enc(img[0]), img[1], str(img[2]), str(img[3])] + src)
                      .encode()))

    # pages
    page_texts = ["1-3, 7", "3–1", "wszystkie", "all", "*", "", "0", "5-", "-5", "1,,2", "2-2", "10-1000",
                  "ą, 3", "1-3;5", " 4 , 2 , 4 ", "999999999999", "1-2-3", "7—9", "1 - 3"]
    for _ in range(250):
        t = m_rng.choice(page_texts) if maybe(0.5) else ", ".join(
            m_rng.choice([str(m_rng.randint(-2, 70)), f"{m_rng.randint(0, 70)}-{m_rng.randint(0, 70)}"])
            for _ in range(m_rng.randint(1, 6)))
        given = ",".join(str(p) for p in sorted(set(m_rng.randint(1, 30) for _ in range(m_rng.randint(0, 12)))))
        items.append(("pages", F.join([t, str(m_rng.choice([0, 1, 5, 20, 60, 200])),
                                       str(m_rng.choice([60, 1, 0, 61, 1000])), given]).encode()))
    return items


def escape(data):
    """The input as the module's fixture keeps it: its bytes, but "\\", control characters and DEL as
    "\\xHH" (smaller than hex, and gzip finds the scenes' repetitions)."""
    return b"".join(b"\\x%02x" % c if c < 0x20 or c in (0x5c, 0x7f) else bytes([c]) for c in data)


def write_fixture(path, items, answers, dump, first):
    module = path.endswith(".gz")
    opener = (lambda p: gzip.GzipFile(p, "wb", mtime=0, compresslevel=9)) if module else (lambda p: open(p, "wb"))
    with opener(path) as f:
        for i, ((mode, inp), raw) in enumerate(zip(items, answers)):
            shown = escape(inp) if module else inp.hex().encode()
            f.write(mode.encode() + b"\t" + shown + b"\t" + hashlib.sha256(raw).hexdigest().encode() + b"\n")
            if dump:
                with open(os.path.join(dump, f"{first + i:05}.txt"), "wb") as d:
                    d.write(raw)


def main():
    oracle = sys.argv[1]
    dump = sys.argv[2] if len(sys.argv) > 2 else None
    if dump:
        os.makedirs(dump, exist_ok=True)
    items = corpus()
    write_fixture(OUT, items, run(oracle, items), dump, 0)
    module = module_corpus(oracle)
    write_fixture(OUT_MODULE, module, run(oracle, module), dump, len(items))
    counts = {}
    for mode, _ in module:
        counts[mode] = counts.get(mode, 0) + 1
    print(len(items), "+", len(module), "inputs", counts)


if __name__ == "__main__":
    main()

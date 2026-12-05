#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt.gz: sessions of the attachments module and what the C++ answered.

    python3 -I tests/oracle/generate.py <the built oracle> [<sessions> [<first seed> [<output>]]]

Run from the repository root (the oracle reads tests/data/office/). A session asks: records
encoded from generated specs (Polish text, emoji, combining marks, ligatures, OCR words in and out
of their text, boxes in and out of the page) and decoded again after random damage and cuts (E);
manifests the same (M); search filters (F); excerpts (X) and the viewer's search text (T);
searches of generated notebooks of PDFs, pictures and documents (S); and the text of RTF files
(generated, then damaged), DOC files and PPT files (LibreOffice's fixtures and compound files built
here, damaged and cut) under random limits (D). Each fixture line: the session as hex, a tab, the
oracle's answer as hex.
"""
import gzip
import os
import random
import struct
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_oracle.txt.gz")
F, R, I, J = "\x1f", "\x1e", "\x1d", "\x1c"

WORDS = ["Zażółć", "gęślą", "jaźń", "żółw", "ŻÓŁW", "łąka", "łąkę", "Wykład", "całka", "oznaczona", "kot", "kotlet",
         "pies", "😀", "ﬁlm", "é", "gęś­lą", "Ąę", "x", "12", "—", "\t", "\n", "  ", "naïve", "Café", "żubrach",
         "macierze", "wyznaczniki", "notatki", "Raport", "końcowy", "𝐀b", "\u0007", "a,b"]
QUERIES = ["zolw", "zolw idzie", "lake zolw", "calka", "wyklad", "raport", "kot", "pies kot", "zubr", "wyzn",
           "   ", "gesla jazn", "macierze", "😀", "film", "nieistniejące", "zażółć", "kotl"]
FILTERS = ["in:pdf", "in:pictures", "w:załączniki", "W:ZALACZNIKI", "typ:zdjęcie", "in:xyz", "12:30", "in:",
           "type:docs", "in:notes", "w:dziennik", "https://x.pl", "in:dokument", "żółw", "a:b:c", ":pdf"]
RTF_PIECES = ["\\par ", "\\line ", "\\tab ", "{\\b ", "}", "{", "\\'bf", "\\'e9", "\\'9c", "\\u380?", "\\u-10179?\\u-8704?",
              "\\uc2 ", "\\uc0 ", "\\ansicpg1250 ", "{\\fonttbl{\\f0 Arial;}}", "{\\*\\generator x;}", "\\~", "\\_", "\\-",
              "\\{", "\\}", "\\\\", "\\emdash ", "\\bullet ", "{\\info{\\title T}}", "\\fs1234567890123", "\\u70000?",
              "\\'4", "\\' 4", "\\'-1", "\\cell ", "\\row ", "\r\n", "\\\n", "Zwykły tekst ", "abc ", "\\u65535?"]


class Gen:
    def __init__(self, seed):
        self.r = random.Random(seed)

    def pick(self, xs):
        return self.r.choice(xs)

    def chance(self, p):
        return self.r.random() < p

    def text(self, n=None):
        n = self.r.randrange(0, 30) if n is None else n
        return " ".join(self.pick(WORDS) for _ in range(n))

    def units(self, s):
        return len(s.encode("utf-16-le")) // 2

    def fraction(self):
        return repr(self.pick([0.0, 1.0, 0.5, 0.123456789, -0.5, 1.5, 0.99999, 1e-9, self.r.random()]))

    def page(self):
        text = self.text()
        if self.chance(0.05):
            text = "ą" * self.r.randrange(199_990, 200_010)
        words = []
        if self.chance(0.4):
            n = self.units(text)
            for _ in range(self.r.randrange(0, 6)):
                start = self.r.randrange(-2, n + 3)
                length = self.r.randrange(-1, 8)
                words.append("%d:%d:%s:%s:%s:%s" % (start, length, self.fraction(), self.fraction(),
                                                     self.fraction(), self.fraction()))
        langs = self.pick(["", "pol+eng", "pol", "ż" * 70])
        return J.join([str(self.r.randrange(5)), text, langs, ";".join(words)])

    def spec(self, kind=None):
        kind = kind or self.r.randrange(1, 13)
        pages = [self.page() for _ in range(self.r.randrange(0, 5))]
        head = "%d,%d,%d,%d,%d" % (kind, self.pick([0, 3, 4294967295]), self.pick([0, 1, 4, -3, 100]),
                                   self.r.randrange(2), self.r.randrange(2))
        return I.join([head] + pages)

    def mutations(self):
        if self.chance(0.4):
            return ""
        return ",".join("%d:%d" % (self.r.randrange(1 << 20), self.r.randrange(256))
                        for _ in range(self.r.randrange(1, 5)))

    def cut(self):
        return str(self.r.randrange(1 << 20)) if self.chance(0.2) else "-1"

    def manifest(self):
        entries = []
        for _ in range(self.r.randrange(0, 5)):
            path = self.pick(["assets/Wykład – ćwiczenia.pdf", "zdjęcia/tablica.jpg", "a.pdf", "", "Ż/ż.docx",
                              "😀.png", "x" * 20000])
            h = "".join(self.pick("0123456789abcdef") for _ in range(self.pick([64, 64, 64, 10])))
            entries.append(I.join([path, str(self.pick([0, 1, 123456, -5])), str(self.pick([0, -5, 1763600000123])), h]))
        return ["M", J.join(entries), self.mutations(), self.cut()]

    def rtf(self):
        body = "".join(self.pick(RTF_PIECES) for _ in range(self.r.randrange(0, 60)))
        head = self.pick(["{\\rtf1 ", "{\\rtf1\\ansi\\ansicpg1250 ", "{\\rtf", "rtf "])
        data = (head + body + self.pick(["}", "", "}}"])).encode("latin-1", "replace")
        return data.hex()

    # ---- compound files (the C++ test's builders) ----------------------------------------------

    def compound(self, streams):
        END = 0xFFFFFFFE
        data, starts, lengths = [], [], []
        for _, b in streams:
            starts.append(len(data))
            for at in range(0, len(b), 512):
                data.append(b[at:at + 512].ljust(512, b"\0"))
            lengths.append((len(b) + 511) // 512)
        dirs = (len(streams) + 1 + 3) // 4
        fat = (1 + dirs + len(data) + 127) // 128
        while (fat + dirs + len(data) + 127) // 128 != fat:
            fat = (fat + dirs + len(data) + 127) // 128
        dir_start = fat
        data_start = dir_start + dirs
        table = [0xFFFFFFFF] * (fat * 128)
        for i in range(fat):
            table[i] = 0xFFFFFFFD
        for i in range(dirs):
            table[dir_start + i] = dir_start + i + 1 if i + 1 < dirs else END
        for k in range(len(streams)):
            for i in range(lengths[k]):
                table[data_start + starts[k] + i] = data_start + starts[k] + i + 1 if i + 1 < lengths[k] else END
        h = bytearray(512)
        h[0:8] = bytes([0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1])
        struct.pack_into("<HHHHH", h, 24, 0x3E, 3, 0xFFFE, 9, 6)
        cutoff = self.pick([0, 0, 4096])
        struct.pack_into("<IIIIII", h, 44, fat, dir_start, 0, 0, cutoff, END)
        struct.pack_into("<II", h, 68, END, 0)
        for i in range(109):
            struct.pack_into("<I", h, 76 + i * 4, i if i < fat else 0xFFFFFFFF)
        out = bytes(h)
        for i in range(fat):
            out += struct.pack("<128I", *table[i * 128:(i + 1) * 128])
        d = bytearray(dirs * 512)
        def entry(index, name, kind, start, size):
            at = index * 128
            u = name.encode("utf-16-le")
            d[at:at + len(u)] = u
            struct.pack_into("<H", d, at + 64, len(u) + 2)
            d[at + 66] = kind
            struct.pack_into("<III", d, at + 68, 0xFFFFFFFF, 0xFFFFFFFF, 0xFFFFFFFF)
            struct.pack_into("<III", d, at + 116, start, size, 0xDEADBEEF)
        entry(0, "Root Entry", 5, END, 0)
        for k, (name, b) in enumerate(streams):
            entry(k + 1, name, 2, data_start + starts[k] if lengths[k] else END, len(b))
        return out + bytes(d) + b"".join(data)

    def word(self):
        marks = ["\r", "\x07", "\x0b", "\x13 PAGE \x14", "\x15", "\x1e", "\x1f", "\x01", "\x0c", "\t"]
        text = "".join(self.pick(WORDS + marks) + self.pick(["", " "]) for _ in range(self.r.randrange(1, 40)))
        text = "".join(c for c in text if ord(c) < 0x10000)
        units = len(text)
        split = self.r.randrange(units + 1)
        while split and ord(max(text[:split], default="a")) > 255:
            split -= 1
        main = self.r.randrange(units + 1)
        word = bytearray(1024)
        struct.pack_into("<HH", word, 0, 0xA5EC, self.pick([0xC1, 0xC1, 0x65]))
        flags = self.pick([0, 0, 0x0200, 0x0100, 0x8000])
        struct.pack_into("<H", word, 10, flags)
        struct.pack_into("<H", word, 32, 14)
        rg_lw = 64
        struct.pack_into("<H", word, rg_lw - 2, 22)
        struct.pack_into("<I", word, rg_lw + 12, main)
        struct.pack_into("<I", word, rg_lw + 16, units - main)
        rg = rg_lw + 88 + 2
        struct.pack_into("<H", word, rg - 2, 93)
        utf16_at = len(word)
        word += text[split:].encode("utf-16-le")
        eight_at = len(word)
        word += bytes(ord(c) for c in text[:split])
        plc = struct.pack("<III", 0, split, units)
        plc += b"\0\0" + struct.pack("<I", (eight_at * 2) | 0x40000000) + b"\0\0"
        plc += b"\0\0" + struct.pack("<I", utf16_at) + b"\0\0"
        clx = b"\x01\x03\x00\xaa\xbb\xcc\x02" + struct.pack("<I", len(plc)) + plc
        table = bytearray(64) + clx
        struct.pack_into("<II", word, rg + 33 * 8, 64, len(clx))
        name = "1Table" if flags & 0x0200 else "0Table"
        return self.compound([("WordDocument", bytes(word)), (name, bytes(table))])

    def ppt(self):
        def rec(kind, body, container=False, instance=0):
            return struct.pack("<HHI", (instance << 4) | (0xF if container else 0), kind, len(body)) + body
        def textatom():
            t = self.text(self.r.randrange(1, 6)).replace("\n", "\r")
            if self.chance(0.5):
                return rec(0x0FA0, t.encode("utf-16-le", "surrogatepass"))
            return rec(0x0FA8, t.encode("latin-1", "replace"))
        s = b""
        at = {}
        slides = b""
        notes = b""
        for k in range(self.r.randrange(0, 5)):
            persist = 10 + k
            atom = bytearray(24)
            notes_id = self.pick([0, 600 + k])
            struct.pack_into("<I", atom, 16, notes_id)
            body = rec(0x03EF, bytes(atom)) + rec(0xF00D, b"".join(textatom() for _ in range(self.r.randrange(0, 3))), True)
            at[persist] = len(s)
            s += rec(0x03EE, body, True)
            slides += rec(0x03F3, struct.pack("<5I", self.pick([persist, persist, 99]), 0, 0, 256 + k, 0))
            if notes_id:
                at[50 + k] = len(s)
                s += rec(0x03F0, rec(0xF00D, textatom(), True), True)
                notes += rec(0x03F3, struct.pack("<5I", 50 + k, 0, 0, notes_id, 0))
        at[1] = len(s)
        s += rec(0x03E8, rec(0x0FF0, slides, True, 0) + rec(0x0FF0, notes, True, 2), True)
        d = b"".join(struct.pack("<II", p | (1 << 20), o) for p, o in at.items())
        dir_at = len(s)
        s += rec(0x1772, d)
        edit_at = len(s)
        s += rec(0x0FF5, struct.pack("<7I", 0, 0, 0, dir_at, 1, 0, 0))
        token = self.pick([0xE391C05F, 0xE391C05F, 0xF3D1C4DF, 1])
        user = rec(0x0FF6, struct.pack("<5I", 20, token, edit_at, 0, 0))
        return self.compound([("Current User", user), ("PowerPoint Document", s)])

    def document(self):
        k = self.r.randrange(6)
        if k < 2:
            fmt, source = "rtf", self.rtf()
        elif k == 2:
            fmt, source = "doc", self.word().hex()
        elif k == 3:
            fmt, source = "ppt", self.ppt().hex()
        else:
            fmt, source = self.pick([("doc", "@stary.doc"), ("doc", "@ascii.doc"), ("ppt", "@slajdy.ppt"),
                                     ("ppt", "@stary.doc"), ("doc", "@slajdy.ppt")])
        return ["D", fmt, source, self.mutations(), self.cut(), str(self.pick([16000000, 30, 5, 0, 100])),
                str(self.pick([4000, 40, 1])), str(self.pick([33554432, 600, 2000]))]

    def search(self):
        files = []
        for i in range(self.r.randrange(1, 5)):
            path = self.pick(["assets/Wykład 3.pdf", "zdjęcia/tablica.jpg", "Raport końcowy.pdf", "a.docx",
                              "Ż/żółw.pptx", "skrypt.pdf", "x"]) + ("" if i == 0 else str(i))
            spec = self.spec(self.pick([1, 1, 2, 3, 4, 6])).replace(I, "\x1b").replace(J, "\x1a")
            files.append(path + J + spec)
        queries = [J.join([self.pick(QUERIES), str(self.pick([10, 1, 0, 3])), str(self.pick([28, 4, 8, 16, 1, 12]))])
                   for _ in range(self.r.randrange(1, 5))]
        return ["S", I.join(files), I.join(queries)]

    def session(self):
        out = []
        for _ in range(self.r.randrange(2, 7)):
            k = self.r.randrange(9)
            if k < 2:
                out.append(["E", self.spec(), self.mutations(), self.cut()])
            elif k == 2:
                out.append(self.manifest())
            elif k == 3:
                out.append(["F", " ".join(self.pick(FILTERS + WORDS[:8]) for _ in range(self.r.randrange(0, 5)))])
            elif k == 4:
                out.append(["X", self.text(self.r.randrange(0, 80)), I.join(self.pick(QUERIES) for _ in range(self.r.randrange(0, 3))),
                            str(self.pick([160, 20, 5, 80, 400]))])
            elif k == 5:
                out.append(["T", self.text(), self.pick(QUERIES), I.join(self.pick(QUERIES) for _ in range(self.r.randrange(0, 3)))])
            elif k == 6:
                out.append(self.search())
            else:
                out.append(self.document())
        return out


def main():
    oracle = sys.argv[1]
    count = int(sys.argv[2]) if len(sys.argv) > 2 else 400
    first = int(sys.argv[3]) if len(sys.argv) > 3 else 0
    out_path = sys.argv[4] if len(sys.argv) > 4 else OUT
    sessions = [R.join(F.join(r) for r in Gen(seed).session()) for seed in range(first, first + count)]
    proc = subprocess.run([oracle], input="".join(s.encode("utf-8", "surrogatepass").hex() + "\n" for s in sessions).encode(),
                          capture_output=True, env=dict(os.environ, LC_ALL="C.UTF-8"), check=True)
    answers = proc.stdout.decode().splitlines()
    assert len(answers) == len(sessions), (len(answers), len(sessions))
    with gzip.open(out_path, "wt", encoding="ascii", compresslevel=9) as out:
        for s, a in zip(sessions, answers):
            out.write(s.encode("utf-8", "surrogatepass").hex() + "\t" + a + "\n")
    print("wrote", len(sessions), "sessions to", out_path)


if __name__ == "__main__":
    main()

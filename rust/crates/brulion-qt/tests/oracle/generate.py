#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt: inputs of brulion-qt's helpers and what Qt 6.12 itself answered.

    python3 -I tests/oracle/generate.py <path to the built rust/tools/qt-oracle binary>

Each line: the oracle's mode, a tab, the input as hex, a tab, Qt's answer (the oracle's line).
The corpus is fixed (seeded): hand-written edge cases (Polish text, white space of every kind,
broken UTF-8, signs, prefixes, NULs, overflow, ties) and generated ones.
"""
import os
import random
import struct
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_oracle.txt")

SPACES = [" ", "\t", "\n", "\x0b", "\x0c", "\r", " ", "\u0085", " ", "　", " "]

UTF8 = [
    b"", b"zazolc", "zażółć gęślą jaźń".encode(), b"\xef\xbb\xbfx", b"\xef\xbb\xbf\xef\xbb\xbf",
    b"\xe2\x82", b"\xe2\x82\xac", b"a\xffb", b"\xc0\xaf", b"\xed\xa0\x80", b"\xf4\x90\x80\x80",
    b"\xf0\x9f\x98", b"\xf0\x9f\x98\x80", b"\x80\x80", b"\xc5", b"x\x00y", b"\xf8\x88\x80\x80\x80",
    b"\xe0\x80\x80", b"\xef\xbf\xbf", b"\xc3\x28", b"\xbf\xef\xbb",
]

TEXTS = [
    "", " ", "a", "  zażółć \t\n gęślą jaźń  ", "   ", "a  b", "\u0085x ", "ŻÓŁW",
    "x　　y", "\t", "😀 😀",
]

CASE_PAIRS = [
    ("ŻÓŁW", "żółw"), ("ᲀ", "в"), ("Ꭰ", "ꭰ"), ("straße", "STRASSE"), ("ſ", "s"), ("ς", "Σ"),
    ("µ", "μ"), ("İ", "i"), ("ı", "I"), ("ǅ", "ǆ"), ("ẞ", "ß"), ("K", "k"), ("Å", "å"),
    ("HTTPS://x", "https://"), ("httpſ://x", "https://"), ("http", "https"), ("Notatka.MD", ".md"),
    ("md", ".md"), ("Błąd: NO MATCH found", "no match"), ("ŹDŹBŁO", "dźb"), ("x", ""), ("", "x"),
    ("𐐀", "𐐨"), ("ϐ", "Β"), ("ϑ", "Θ"), ("ẛ", "ṡ"), ("Ⓐ", "ⓐ"), ("ꮰ", "Ꮰ"),
]

INTS = [
    "42", " 42 ", "+7", "-3", "4x", "", "99999999999", "0x10", "012", "١", " 42", "42 ",
    " 42", "42\x00z", "42\x00ż", "\t-12\n", "+-1", "- 1", "--1", "2147483647", "2147483648",
    "-2147483648", "-2147483649", "9223372036854775807", "9223372036854775808",
    "-9223372036854775808", "-9223372036854775809", "18446744073709551616", "1e3", "1.0", " ",
    "+", "-", "0", "-0", "00000000000000000000042", "4 2", "42\r\n", "\x0b42\x0c", "0b11", "żółw",
    "１２", "0x", "12345678901234567890123",
]

UINTS = [
    (10, "42"), (10, " 42 "), (10, "+5"), (10, "-5"), (8, "100644"), (8, "1o0644"), (8, "0x10"),
    (8, "8"), (16, "0x10"), (16, "0X1f"), (16, "ff"), (16, "FF "), (16, "0x"), (16, "g"), (0, "0x10"),
    (0, "010"), (0, "0b101"), (0, "0B2"), (0, "10"), (0, "0"), (2, "0b101"), (2, "101"), (2, "0x1"),
    (10, "4294967295"), (10, "4294967296"), (16, "ffffffff"), (16, "100000000"), (10, "1\x00x"),
    (10, ""), (10, " "), (36, "zz"), (16, "żółw"), (10, " 1"), (16, "+0x1A"), (10, "0b1"),
]

DOUBLES = [
    "42", " 42 ", "1e3", "+5", "-.5", "5.", ".", " 42", "42 ", "inf", "INF", "+inf",
    "-inf", "Inf", "nan", "NaN", "+nan", "-nan", "Infinity", "infinity", "0x10", "1,5", "1 000",
    "١٢", "1e400", "1e-400", "-1e400", "12abc", "", "4.2e", "--1", "1e+", "1e-5", "1E5", ".5e1",
    "5.e1", "e5", "+.e1", "0e5", "0.0e-999", "00.000", "-0", "1_0", "1.2.3", "2.2250738585072014e-308",
    "4.9e-324", "2.4e-324", "1.7976931348623157e308", "1.7976931348623159e308", "\t3.14\n",
    "0.1", "123456789012345678901234567890", "1e", "１", "3.14zł", "1d", "1f", "0x1p3",
    "0." + "0" * 400 + "1", "1" + "0" * 400, "\x0042", "42\x00",
]

NUMBER_VALUES = [
    0.0, -0.0, 0.125, 2.5, -2.5, 0.5, 1.5, 3.5, 0.0625, 1.005, 2.675, 1e-7, 123456789.125, 9.5,
    99.95, 0.25, 0.75, 12.35, 12.5, 13.5, -0.4, -0.04, 0.005, 1234567890125.0, 1234567890135.0,
    0.0001, 0.00001, 1e12, 1e11, 123456789012.5, 0.1, 33.333333333333336, 2e-7, 1e300, 1e-300,
    5e-324, 1.7976931348623157e308, 9.999999999999999e22, 1e23, 0.3, 2.0 / 3.0, -1.0 / 3.0,
    1e15, 1e16, 1e21, 1e22, 123.456, 0.045, 0.0045, 1.45, 8.5, 0.95, 9.95, 999.5, 0.999,
    float("inf"), float("-inf"), float("nan"), 2 ** 53, 2 ** 53 + 2.0, 1.25e-5, 6.02214076e23,
]

BASE64 = [
    b"", b"a", b"ab", b"abc", b"abcd", "Zażółć".encode(), b"\x00\xff\x10", b"jan:tajne",
]
BASE64_TEXT = [
    b"", b"YQ==", b"YWI=", b"YWJj", b"YWI", b"YQ", b"Y", b"YW=I", b"YWI==", b"Y Q==", b"YQ=a",
    b"=YQ=", b"YQ=\n", b"Y Q=\n=x", "żółw".encode(), b"YWJj\nZGVm", b"YW_J-", b"====", b"YQ==YQ==",
    b"Y===", b"AAAA", b"//+/", b"YQ=", b"YWJjZA==", b"YWJjZA=", b"!!!!",
]


def number_rows(r):
    values = list(NUMBER_VALUES)
    for _ in range(300):
        kind = r.randrange(5)
        if kind == 0:
            values.append(r.uniform(-1000, 1000))
        elif kind == 1:
            values.append(struct.unpack("<d", struct.pack("<Q", r.getrandbits(64)))[0])
        elif kind == 2:
            values.append(r.randint(-10 ** 6, 10 ** 6) / 10 ** r.randint(0, 8))
        elif kind == 3:
            # Ties at some precision: an odd multiple of 5 · 10^-k that a double holds exactly.
            values.append((2 * r.randint(0, 2000) + 1) / 2 ** r.randint(1, 12))
        else:
            values.append(r.uniform(-1, 1) * 10 ** r.randint(-30, 30))
    rows = []
    for v in values:
        for fmt in "feg":
            for precision in [0, 1, 2, 3, 6, 12, 17, 20]:
                if fmt == "g" and precision == 0:
                    continue
                rows.append(("number", ("%s %d %s" % (fmt, precision, repr(v))).encode()))
    return rows


def generated_text(r, alphabet, n):
    return "".join(r.choice(alphabet) for _ in range(r.randint(0, n)))


def rows():
    r = random.Random(20261204)
    out = []
    for b in UTF8:
        out.append(("fromutf8", b))
    for _ in range(100):
        out.append(("fromutf8", bytes(r.choice([0x41, 0x80, 0xbf, 0xc5, 0xbc, 0xe2, 0x82, 0xac, 0xf0, 0x9f, 0xef, 0xbb, 0xff, 0x00])
                                      for _ in range(r.randint(0, 10)))))
    for t in TEXTS + [generated_text(r, ["a", "ż"] + SPACES, 12) for _ in range(60)]:
        out.append(("simplified", t.encode()))
    pairs = CASE_PAIRS + [(generated_text(r, "aAżŻſsSςσΣİiIµμ", 6), generated_text(r, "aAżŻſsSςσΣİiIµμ", 4)) for _ in range(150)]
    for a, b in pairs:
        for mode in ["icase", "icasestarts", "icaseends", "icasecontains"]:
            out.append((mode, ("%s\n%s" % (a, b)).encode()))
    ints = INTS + [generated_text(r, "0123456789 +-\t xż\x00", 8) for _ in range(150)]
    for t in ints:
        for mode in ["strtoint", "strtoll"]:
            out.append((mode, t.encode()))
        out.append(("bytetoll", t.encode()))
    uints = UINTS + [(r.choice([0, 2, 8, 10, 16]), generated_text(r, "0123456789abfxXB +-\t", 8)) for _ in range(150)]
    for base, t in uints:
        for mode in ["bytetouint", "strtouint"]:
            out.append((mode, ("%d %s" % (base, t)).encode()))
    doubles = DOUBLES + [generated_text(r, "0123456789.eE+-  nainfx", 10) for _ in range(300)]
    for t in doubles:
        out.append(("strtod", t.encode()))
    out += number_rows(r)
    base64 = BASE64 + [bytes(r.getrandbits(8) for _ in range(r.randint(0, 20))) for _ in range(60)]
    for b in base64:
        out.append(("tobase64", b))
    texts = BASE64_TEXT + [generated_text(r, "ABCabc019+/= \n_-", 12).encode() for _ in range(200)]
    for b in texts:
        out.append(("frombase64", b))
        out.append(("frombase64strict", b))
    # QString::arg: markers of every form, arguments holding markers, one to three arguments.
    templates = ["%1", "Linia %1: %2", "%2 przed %1", "%1 i %1", "%2 %3", "%L1%", "%123", "bez", "%%1", "%",
                 "%L", "%L%1", "% 1", "%0 %1", "%99 %100", "%1%2%3", "%3 %1 %3", "„%1” – %2 (%3%)", "%9 %10 %11",
                 "%1 żółw %", "%A1"]
    args = ["", "a", "%1", "%2 ż", "Żółw", "%L1", "🦕", "%"]
    rng = random.Random(20261204)
    for t in templates:
        for n in (1, 2, 3):
            out.append(("arg", "\x1f".join([t] + [rng.choice(args) for _ in range(n)]).encode()))
    for _ in range(300):
        t = "".join(rng.choice(["%", "1", "2", "L", "9", "0", "x ", "ż", "%1", "%2"]) for _ in range(rng.randint(0, 8)))
        n = rng.randint(1, 3)
        out.append(("arg", "\x1f".join([t] + [rng.choice(args) for _ in range(n)]).encode()))
    # QString::toHtmlEscaped and QTextBoundaryFinder's graphemes (no Devanagari: Qt breaks inside
    # surrogate pairs and CR LF in such text, which a Rust string cannot show — boundary.rs).
    pieces = ["a", "ż", "a\u0328", "e\u0301\u0301", "👍", "👍🏽", "👨\u200d👩\u200d👧", "🏳️\u200d🌈", "🇵🇱", "🇩🇪",
              "🇺", "☕", "😀", "\r\n", "\r", "\n", " ", "한", "각", "\u1100\u1161\u11a8", "\u200d", "\u00ad",
              "<", ">", "&", "\"", "'", "&amp;", "🧑\u200d💻", "©️", "❤️", "1️⃣", "\u0e01\u0e33", "\U0001F3FB", "x"]
    rng2 = random.Random(20261205)
    for _ in range(500):
        t = "".join(rng2.choice(pieces) for _ in range(rng2.randint(0, 8)))
        out.append(("graphemes", t.encode()))
        if rng2.random() < 0.3:
            out.append(("htmlescape", t.encode()))
    return out


def main():
    oracle = sys.argv[1]
    inputs = rows()
    data = "".join("%s %s\n" % (mode, b.hex()) for mode, b in inputs).encode()
    lines = subprocess.run([oracle], input=data, capture_output=True, check=True).stdout.decode().splitlines()
    assert len(lines) == len(inputs)
    with open(OUT, "w") as out:
        for (mode, b), line in zip(inputs, lines):
            assert line != "?", mode
            out.write("%s\t%s\t%s\n" % (mode, b.hex(), line))
    print("%d rows" % len(inputs))


if __name__ == "__main__":
    main()

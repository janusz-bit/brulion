#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt: JSON documents and what Qt 6's QJsonDocument made of them.

    python3 -I tests/oracle/generate.py <path to the built rust/tools/qt-oracle binary>

Each line: the input as hex, a tab, then "ERR <code>" or "OK <indented as hex> <compact as hex>"
(the indented text "-" when it is very long).
The corpus is fixed (seeded): hand-written edge cases, generated documents (Polish text, emoji,
escapes, lone surrogates, numbers of every shape, duplicate keys, white space) and their
mutations (cut, a byte changed, a byte added).
"""
import os
import random
import subprocess
import struct
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_oracle.txt")

EDGES = [
    b"", b" ", b"{}", b"[]", b" {} ", b"\t[\n]\r\n", b"{", b"[", b"}", b"]", b"[1", b"{\"a\"", b"{\"a\":",
    b"{\"a\":1", b"[1,]", b"{\"a\":1,}", b"[,1]", b"[1 2]", b"[1x]", b"{\"a\" 1}", b"{\"a\":}", b"{1:2}",
    b"\"str\"", b"1", b"true", b"null", b"[nul]", b"[tru]", b"[fals]", b"[n]", b"[nulll]", b"[truex]",
    b"[1.5]", b"[1e20]", b"[100.0]", b"[0.5]", b"[1e-7]", b"[-0.0]", b"[1.]", b"[.5]", b"[-.5]",
    b"[1e400]", b"[1e-400]", b"[-1e-400]", b"[123456789012345678901234567890]", b"[1e]", b"[1e+]",
    b"[.]", b"[-.]", b"[.e5]", b"[0.]", b"[-0]", b"[-]", b"[+1]", b"[1E5]", b"[0e0]", b"[5e-324]",
    b"[1e-324]", b"[3e-324]", b"[2.4703282292062328e-324]", b"[2.4703282292062327e-324]", b"[0e-999]",
    b"[0.0e400]", b"[1.7976931348623157e308]", b"[1.7976931348623159e308]", b"[2.5e-3]", b"[-1.5e300]",
    b"[1e21]", b"[1e22]", b"[123e-2]", b"[0.000001234]", b"[1234.5678e10]", b"[1.0000000000000002]",
    b"[0.1,1e-5,0.0001,1234567.5,1e16,1.5e16,12345678901234567890]",
    b"[9223372036854775807,9223372036854775808,-9223372036854775808,-9223372036854775809]",
    b"[01]", b"[00]", b"[-01]", b"[1.2.3]", b"[1e5e5]", b"[--1]", b"[0x10]", b"[Infinity]", b"[NaN]",
    b"[1e-5, 1e-4, 1e-3, 0.01, 0.1, 1, 10, 100, 1e3, 1e15, 1e16, 1e17, 1e18, 1e19, 1e20]",
    b"[0.3, 2.675, 1.1e-10, 123456.789, 98765432109876543210.5, 4.35, 0.1e1, 33.333333333333336]",
    "\ufeff[1]".encode(), b"\xef\xbb\xbf", b"\xef\xbb\xbf[]", b"\xef\xbb[]", b"[1]\x00", b"[1] x",
    b"[\"a\nb\"]", b"[\"\\u00e9\\ud83d\\ude00\"]", b"[\"\x7f\"]", b"[\"\\ud800\"]", b"[\"\\udc00x\"]",
    b"[\"\\ud800\\ud800\"]", b"[\"\\ude00\\ud83d\"]", b"[\"\\x\"]", b"[\"\\u12\"]", b"[\"\\uZZZZ\"]",
    b"[\"\\u0000\\u001f\\u0020\"]", b"[\"\\/\\b\\f\\n\\r\\t\\\"\\\\\"]", "[\"\\ż\"]".encode(), b"[\"\xc3\"]",
    b"[\"\xed\xa0\x80\"]", b"[\"\xef\xbf\xbe\"]", b"[\"\xf4\x90\x80\x80\"]", b"[\"\xc0\xaf\"]",
    b"[\"\xe0\x80\xaf\"]", b"[\"\xf0\x9f\x98\x80\"]", b"[\"abc", b"[\"abc\\", b"[\"abc\\u00", b"{\"\":1}",
    b"{\"a\":1,\"a\":2}", b"{\"b\":1,\"a\":2,\"b\":3}", b"{\"\\u0061\":1,\"a\":2}", b"{\"a\":2,\"\\u0061\":1}",
    "{\"z\":1,\"ą\":2,\"a\":3,\"Ż\":4,\"😀\":5,\"\uff01\":6}".encode(),
    "{\"\\ud83d\\ude00\":1,\"\\uff01\":2}".encode(), b"{\"\\ud83d\\ude00\":1,\"\xef\xbc\x81\":2}",
    b"[{},[],{\"x\":{}},[[]],{\"y\":[{}]}]", b"[true,false,null]", b"{\"a\":[1,{\"b\":null}],\"c\":\"d\"}",
    b"[" * 1024 + b"]" * 1024, b"[" * 1025 + b"]" * 1025, b"[" * 1024 + b"1" + b"]" * 1024,
    b"{\"a\":" * 1024 + b"1" + b"}" * 1024, b"{\"a\":" * 1025 + b"1" + b"}" * 1025,
    b"[\"\x01\x02\x1b\"]", b"[\"\t\"]", b"  \n [ 1 , 2 ] \n ", b"[1]\n\n", b"[1]\x0b",
]

POLISH = ["Zażółć gęślą jaźń", "żółw", "Łódź", "ąćęłńóśźż", "ĄĆĘŁŃÓŚŹŻ", "Dziś: 2026-12-04", "😀🔑", "a\"b",
          "back\\slash", "tab\there", "nowa\nlinia", "", " ", "x" * 12, "\u0007", "\u007f", "\u00a0nbsp",
          "\ufeffbom", "\u2028\u2029", "שלום", "日本語", "e\u0301"]


def gen_number(r):
    kind = r.randrange(12)
    if kind == 0:
        return str(r.randint(-10**6, 10**6))
    if kind == 1:
        return str(r.randint(-2**63, 2**63 - 1))
    if kind == 2:
        return str(r.randint(-10**30, 10**30))
    if kind == 3:
        return repr(r.uniform(-1e6, 1e6))
    if kind == 4:
        bits = r.getrandbits(64)
        d = struct.unpack("<d", struct.pack("<Q", bits))[0]
        if d != d or d in (float("inf"), float("-inf")):
            return "1.5"
        return repr(d)
    if kind == 5:
        return "%de%d" % (r.randint(-99, 99), r.randint(-30, 30))
    if kind == 6:
        return "%d.%se%+d" % (r.randint(0, 999), "".join(r.choice("0123456789") for _ in range(r.randint(1, 8))), r.randint(-320, 320))
    if kind == 7:
        return r.choice(["1.", ".5", "-.5", "1.e5", "0.000", "-0", "-0.0", "1E+2", "1e-2", "100.000"])
    if kind == 8:
        return "%d.%d" % (r.randint(0, 10**8), r.randint(0, 10**8))
    if kind == 9:
        return repr(r.choice([0.1, 0.2, 0.3, 1/3, 2/3, 1e-5, 1e-4, 1e-3, 1e15, 1e16, 1e17, 1e21, 1e22, 1e23]) * r.choice([1, -1, 10, 0.1]))
    if kind == 10:
        return repr(r.uniform(-1, 1) * 10 ** r.randint(-20, 20))
    return str(r.randint(0, 100))


def gen_string(r):
    s = r.choice(POLISH)
    if r.random() < 0.2:
        s = s + r.choice(POLISH)
    out = []
    for ch in s:
        c = ord(ch)
        roll = r.random()
        if ch == '"' or ch == '\\':
            out.append("\\" + ch)
        elif c < 0x20 and roll < 0.7:
            out.append("\\u%04x" % c if roll < 0.35 else {"\n": "\\n", "\t": "\\t"}.get(ch, "\\u%04x" % c))
        elif roll < 0.08:
            if c > 0xffff:
                c -= 0x10000
                out.append("\\u%04x\\u%04x" % (0xd800 + (c >> 10), 0xdc00 + (c & 0x3ff)))
            else:
                out.append("\\u%04X" % c if r.random() < 0.5 else "\\u%04x" % c)
        else:
            out.append(ch)
    if r.random() < 0.05:
        out.append(r.choice(["\\ud800", "\\udfff", "\\x", "\\/", "\\q"]))
    return '"' + "".join(out) + '"'


def ws(r):
    return r.choice(["", "", "", " ", "\n", "\t", "\r\n", "  "])


def gen_value(r, depth):
    roll = r.random()
    if depth > 2 or roll < 0.4:
        return r.choice([gen_number, gen_number, gen_string])(r) if r.random() < 0.85 else r.choice(["true", "false", "null"])
    if roll < 0.65:
        return gen_array(r, depth + 1)
    return gen_object(r, depth + 1)


def gen_array(r, depth=0):
    items = [ws(r) + gen_value(r, depth) + ws(r) for _ in range(r.randint(0, 4))]
    return "[" + ",".join(items) + "]"


def gen_object(r, depth=0):
    keys = [gen_string(r) for _ in range(r.randint(0, 4))]
    if keys and r.random() < 0.2:
        keys.append(r.choice(keys))
    members = [ws(r) + k + ws(r) + ":" + ws(r) + gen_value(r, depth) + ws(r) for k in keys]
    return "{" + ",".join(members) + "}"


def corpus():
    r = random.Random(20261204)
    docs = list(EDGES)
    generated = []
    for _ in range(400):
        text = ws(r) + (gen_object(r) if r.random() < 0.6 else gen_array(r)) + ws(r)
        generated.append(text.encode("utf-8", "surrogatepass"))
    docs += generated
    for _ in range(300):
        d = bytearray(r.choice(generated))
        if not d:
            continue
        op = r.randrange(3)
        at = r.randrange(len(d))
        if op == 0:
            d = d[:at]
        elif op == 1:
            d[at] = r.randrange(256)
        else:
            d.insert(at, r.choice(b"{}[],:\"\\ 0.e-+xn\x00\xc3\xff"))
        docs.append(bytes(d))
    numbers = [gen_number(r) for _ in range(400)]
    docs += [("[" + n + "]").encode() for n in numbers]
    return docs


def main():
    oracle = sys.argv[1]
    docs = corpus()
    data = "".join("json %s\n" % d.hex() for d in docs).encode()
    lines = subprocess.run([oracle], input=data, capture_output=True, check=True).stdout.decode().splitlines()
    assert len(lines) == len(docs)
    with open(OUT, "w") as out:
        for doc, line in zip(docs, lines):
            parts = line.split(" ")
            if parts[0] == "ERR":
                out.write("%s\tERR %s\n" % (doc.hex(), parts[1]))
            else:
                # (The indented text of the 1024-deep documents is megabytes: compact only.)
                indented = parts[1] if len(parts[1]) < 20000 else "-"
                out.write("%s\tOK %s %s\n" % (doc.hex(), indented, parts[2]))
    print("%d documents" % len(docs))


if __name__ == "__main__":
    main()

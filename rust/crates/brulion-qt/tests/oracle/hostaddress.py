#!/usr/bin/env python3
"""Writes tests/qt_hostaddress.txt: address texts and what Qt 6's QHostAddress made of them.

    python3 -I tests/oracle/hostaddress.py <path to the built rust/tools/qt-oracle binary>

Each line: the text as hex, a tab, then "NULL" or "<4|6> <toString()> <isLoopback> <toIPv4Address
ok> <toIPv4Address>". The corpus is fixed (seeded): hand-written edge cases (inet_aton forms,
octal and hex parts, white space, scopes, IPv4 tails, mapped addresses) and generated ones.
"""
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_hostaddress.txt")

EDGES = [
    "100.98.93.11", "1", "0x7f.1", "100.064.0.1", " 100.64.0.7 ", "100.64. 0.7", "+1.2.3.4", "-1.2.3.4",
    "fd7a:115c:a1e0::6432:5d0c", "::ffff:100.98.93.11", "::", "::1", "fe80::1%eth0", "0x12::1", "1::",
    "1:2:3:4:5:6:7:8", "1:0:0:2:0:0:0:3", "::ffff:0.0.0.0", "nonsense", "", " ", "fe80::1%eth 0", "fe80::1%",
    "fe80::1%a%b", "1.2.3", "1.2.3.4.5", "256.1.1.1", "1.2.3.256", "1.65536", "1.2.65536", "4294967295",
    "4294967296", "01.02.03.04", "0x1.0x2.0x3.0x4", "1.2.3.4:80", "[::1]", "::ffff:1.2.3", "::ffff:01.2.3.4",
    "1:2:3:4:5:6:7::", "::1:2:3:4:5:6:7", "1:2:3:4:5:6:7:8:9", "12345::1", "1:2:3:4:5:6:1.2.3.4", "::1.2.3.4",
    "::0.0.0.1", "::0.0.1.0", "ffff::", "FD7A:115C:A1E0::1", "1.2.3.4 ", "1 .2.3.4", "::ffff:7f00:1", " ::1",
    "127.0.0.1", "127.255.255.254", "0.0.0.0", "0", "00", "08", "0x", "0x.1", "1.", ".1", "1..2", "1.2.3.",
    "0b1.0", "0B11", "1e3", "１.2.3.4", "1.2.3.٤", "żółw", "1:2", ":", "::::", ":::1", "1:::2", "1::2::3",
    "::ffff:255.255.255.255", "::ffff:256.0.0.0", "::1.2.3", "1.2.3.4::", "::fffff:1", "0:0:0:0:0:0:0:1",
    "0:0:0:0:0:ffff:100.64.0.1", "2001:db8::1:0:0:1", "2001:db8:0:0:1:0:0:1", "2001:0:0:1::1",
    "1:0:0:0:1:0:0:0", "fe80:0:0:0:0:0:0:1%25", "::%eth0", "::1%lo", "100.64.0.0", "100.127.255.255",
    "100.128.0.0", "100.63.255.255", "fd7a:115c:a1e1::1", "fd7a:115c:a1e0:ffff::", "::ffff:192.168.1.10",
    "\t100.64.0.1\n", "100.64.0.1\x00", "1.2\x003.4", "+0x10.1", "0x+1.1", " +1", "1:2:3:4:5:6:7:+8",
    "1:2:3:4:5:6:7: 8", "1: 2::3", "0x1:2::3", "1:2:3:4:5:6:7:8%", "a:b:c:d:e:f:a:b", "A::B", "g::1",
    "::ffff:0x7f.0.0.1", "::ffff:127.0.0.01", "1.2.3.0x4", "0377.0377.0377.0377", "0400.0.0.0", "1.0x10000",
    "1.2.0x10000", "99999999999999999999", "1.99999999999999999999", "::1 ", " 1.2.3.4  ",
]


def generated(r):
    out = []
    for _ in range(250):
        kind = r.randrange(6)
        if kind == 0:
            parts = [str(r.randint(0, 300)) for _ in range(r.randint(1, 5))]
            out.append(".".join(parts))
        elif kind == 1:
            words = ["%x" % r.randint(0, 0xffff) if r.random() < 0.7 else "0" for _ in range(8)]
            at = r.randint(0, 7)
            length = r.randint(0, 8 - at)
            if r.random() < 0.6 and length > 0:
                text = ":".join(words[:at]) + "::" + ":".join(words[at + length:])
            else:
                text = ":".join(words)
            out.append(text)
        elif kind == 2:
            out.append("::ffff:%d.%d.%d.%d" % tuple(r.randint(0, 260) for _ in range(4)))
        elif kind == 3:
            out.append("".join(r.choice("0123456789abcdefx.:% +-") for _ in range(r.randint(1, 14))))
        elif kind == 4:
            out.append("%s.%s" % (r.choice(["0x", "0", ""]) + str(r.randint(0, 255)), r.randint(0, 2**24)))
        else:
            out.append("fe80::%x%%%s" % (r.randint(0, 0xffff), r.choice(["eth0", "1", "wlp3s0", "", "lo"])))
    return out


def main():
    oracle = sys.argv[1]
    texts = EDGES + generated(random.Random(20261204))
    data = "".join("hostaddress %s\n" % t.encode().hex() for t in texts).encode()
    lines = subprocess.run([oracle], input=data, capture_output=True, check=True).stdout.decode().splitlines()
    assert len(lines) == len(texts)
    with open(OUT, "w") as out:
        for text, line in zip(texts, lines):
            out.write("%s\t%s\n" % (text.encode().hex(), line))
    print("%d addresses" % len(texts))


if __name__ == "__main__":
    main()

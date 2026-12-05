#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt.gz: inputs of the media module and what the C++ module made of them.

    python3 -I tests/oracle/generate.py <the built oracle> [<dump folder>]

The oracle is `oracle.cpp` here linked with the C++ module (see its header). Each line of the
fixture: the mode, a tab, the input as hex, a tab, the SHA-256 of the answer (the format
`oracle.cpp` and `tests/qt_oracle.rs` share). With a dump folder the answers are also written
there (`NNNNN.txt`).

The corpus (seeded): file names; `#t=` fragments of every form and mutations of them; times;
voice notes' names; WAV files of every sample format (RIFF and RF64, extensible, odd chunks,
stated sizes of 0, 0xFFFFFFFF and too many, cut anywhere, hostile headers) read, mixed, metered,
resampled to 16 kHz and written again; floats as 16-bit samples; the resampler between common and
odd rates; transcripts — text, sentences, paragraphs under random rules, moment links, blocks —
and their places under embeds in outlines and documents.
"""
import gzip
import hashlib
import math
import os
import random
import struct
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_oracle.txt.gz")
rng = random.Random(20261204)
F = "\x1f"
R = "\x1e"
G = "\x1d"

EXTS = ["mp3", "M4A", "ogg", "opus", "wav", "flac", "aac", "mp4", "webm", "mkv", "mov", "png", "md", "", "mp3.md",
        "WEBM", "m4v", "oga", "weba", "3gp", "avi"]


def kinds():
    out = []
    for _ in range(300):
        name = rng.choice(["Nagranie 2026-11-20 18.30", "głos", "Wykład ŻÓŁW", "a", "", ".", "x y", "film.mp3",
                           "🦕"])
        folder = rng.choice(["", "assets/", "Wakacje/Zakopane ąę/", "/abs/", "a\\b/"])
        out.append(("kind", folder + name + ("." + rng.choice(EXTS) if rng.random() < 0.9 else "")))
    return out


TIMES = ["83", "83.5", "1.234", ".5", "0", "01:23", "1:23", "1:02:03", "00:01:02.5", "90:00", "npt:10", "NPT:10",
         "", "abc", "-5", "1:60", "1:60:00", "1:2:3:4", "smpte-30:0:02:00", "clock:2026-11-20T18:30:00Z", "90000",
         "86400", "86400.0005", "1m23s", "1h2m3s", "90s", "5m", "2H", "1.5s", "3s2m", "1m2m", "1.5m", "٣", "３",
         "1.23456789", "999999999", "1000000000", "59.9999", "1:59.9995", "0:00", "12:", ":12", "5.", ".", "1h",
         "1hs", "h", "s5", "1.5.5", "000001:00", "1234567:00", "1h2m3.25s", "1e3", " 7 ", "5ſ", "1:023", "60"]


def fragment():
    parts = []
    for _ in range(rng.randint(0, 3)):
        r = rng.random()
        if r < 0.7:
            v = rng.choice(TIMES)
            if rng.random() < 0.4:
                v = v + "," + rng.choice(TIMES)
            if rng.random() < 0.1:
                v = v + "," + rng.choice(TIMES)
            if rng.random() < 0.15:
                v = v.replace(":", "%3A").replace(",", "%2C")
            key = rng.choice(["t", "T", " t ", "tt", "t\u00a0", "ť"])
            parts.append(key + "=" + rng.choice(["", " "]) + v)
        else:
            parts.append(rng.choice(["autoplay=1", "loop", "page=3", "Notatki", "t", "=5", "%zz=1", "t=%zz"]))
    return "&".join(parts)


def floats_hex(values):
    return b"".join(struct.pack("<f", v) for v in values).hex()


def wav(fmt_tag, channels, rate, bits, data, stated=None, extensible=False, extra=False, rf64=False, ds64=None):
    fmt = struct.pack("<HHIIHH", 0xFFFE if extensible else fmt_tag, channels, rate,
                      (rate * channels * bits // 8) & 0xFFFFFFFF, (channels * bits // 8) & 0xFFFF, bits)
    if extensible:
        fmt += struct.pack("<HHIH", 22, bits, 0, fmt_tag) + b"\x00\x00\x00\x00\x10\x00\x80\x00\x00\xAA\x00\x38\x9B\x71"
    body = b"WAVE"
    if ds64 is not None:
        body += b"ds64" + struct.pack("<I", 28) + struct.pack("<QQQI", 0, ds64, 0, 0)
    body += b"fmt " + struct.pack("<I", len(fmt)) + fmt
    if extra:
        body += b"LIST" + struct.pack("<I", 5) + b"INFOx\x00"
    body += b"data" + struct.pack("<I", (len(data) if stated is None else stated) & 0xFFFFFFFF) + data
    return (b"RF64" if rf64 else b"RIFF") + struct.pack("<I", len(body) & 0xFFFFFFFF) + body


def samples_bytes(bits, floats, values):
    out = b""
    for v in values:
        if floats and bits == 32:
            out += struct.pack("<f", v)
        elif floats:
            out += struct.pack("<d", v)
        elif bits == 8:
            out += bytes([max(0, min(255, int(round(v * 128 + 128))))])
        elif bits == 16:
            out += struct.pack("<h", max(-32768, min(32767, int(v * 32768))))
        elif bits == 24:
            out += struct.pack("<i", max(-8388608, min(8388607, int(v * 8388608))))[:3]
        else:
            out += struct.pack("<i", max(-2147483648, min(2147483647, int(v * 2147483648))))
    return out


def signal(n):
    kind = rng.random()
    if kind < 0.3:
        hz = rng.choice([100, 440, 1000, 3000, 7900, 9000])
        return [0.7 * math.sin(2 * math.pi * hz * i / 48000) for i in range(n)]
    if kind < 0.5:
        return [rng.choice([1.0, -1.0, 0.0, 2.0, -3.0, 1e-30, 0.5]) for _ in range(n)]
    return [rng.uniform(-1.2, 1.2) for _ in range(n)]


def wavs():
    out = []
    for _ in range(700):
        floats = rng.random() < 0.3
        bits = rng.choice([32, 64]) if floats else rng.choice([8, 16, 24, 32])
        if rng.random() < 0.05:
            bits = rng.choice([0, 4, 12, 16, 48])
        channels = rng.choice([1, 1, 2, 2, 3, 6, 16, 0, 17, 32])
        rate = rng.choice([8000, 16000, 22050, 44100, 48000, 96000, 768000, 768001, 1, 0, 11025, 37])
        frames = rng.choice([0, 1, 2, 10, 100, 400, 1200])
        if rate < 8000:  # (resampled to 16 kHz: a few frames are thousands of samples)
            frames = min(frames, 2)
        frames = min(frames, 2400 // max(channels, 1))
        data = samples_bytes(bits, floats, signal(frames * max(channels, 1))) if bits in (8, 16, 24, 32, 64) else \
            bytes(rng.randrange(256) for _ in range(frames))
        if floats and rng.random() < 0.1:
            data += struct.pack("<f", float("nan")) + struct.pack("<f", float("inf"))
        tag = 3 if floats else 1
        if rng.random() < 0.05:
            tag = rng.choice([2, 7, 0x55, 0, 0xFFFE])
        stated = rng.choice([None] * 6 + [0, 0xFFFFFFFF, len(data) + 400, max(0, len(data) - 3), 1])
        rf64 = rng.random() < 0.1
        ds64 = rng.choice([None, len(data), len(data) // 2, 2 ** 63 + 5]) if rf64 else None
        f = wav(tag, channels, rate, bits, data, stated, rng.random() < 0.2, rng.random() < 0.2, rf64, ds64)
        r = rng.random()
        if r < 0.1:
            f = f[:rng.randrange(len(f) + 1)]
        elif r < 0.15:
            i = rng.randrange(len(f))
            f = f[:i] + bytes([rng.randrange(256)]) + f[i + 1:]
        elif r < 0.18:
            f = b"RIFF\x04\x00\x00\x00" + rng.choice([b"WAVE", b"AVI ", b"WAV"])
        out.append(("wav", f.hex()))
    # data before fmt, only a header
    out.append(("wav", (b"RIFF" + struct.pack("<I", 12) + b"WAVEdata" + struct.pack("<I", 2) + b"\x00\x40").hex()))
    out.append(("wav", b"RIFF\x04\x00\x00\x00WAVE".hex()))
    return out


def pcm_rows():
    out = []
    for _ in range(300):
        values = signal(rng.choice([0, 1, 7, 100]))
        values += rng.choice([[], [float("nan")], [float("inf"), float("-inf")], [1e-45, -0.0, 0.99999, -0.99999]])
        rng.shuffle(values)
        out.append(("pcm16", floats_hex(values)))
    for _ in range(200):
        a, b = rng.choice([(48000, 16000), (44100, 16000), (8000, 16000), (22050, 16000), (16000, 48000),
                           (16000, 16000), (0, 16000), (16000, -1), (3, 7), (96000, 11025), (44100, 48000),
                           (1, 1000), (768000, 16000)])
        n = rng.choice([0, 1, 2, 31, 32, 33, 100, 700])
        if a < 100:
            n = min(n, 31)
        out.append(("resample", F.join([floats_hex(signal(n)), str(a), str(b)])))
    for _ in range(100):
        out.append(("mono", F.join([floats_hex(signal(rng.randint(0, 20))), str(rng.choice([0, 1, 2, 3, 5, -1]))])))
    for _ in range(60):
        out.append(("header", F.join([str(rng.choice([16000, 0, -5, 48000, 2 ** 31 - 1])),
                                      str(rng.choice([1, 2, 0, 16, 17, -1])),
                                      str(rng.choice([0, 32000, -1, 2 ** 32, 2 ** 40, 0xFFFFFFFF - 36]))])))
    return out


WORDS = ["Dzień", "dobry", "dobry.", "Kupić", "mleko.", "#projekt", "#12", "[[Strona]]", "((abc))", "{{data}}", "\\",
         "C:\\Windows", "👨‍👩‍👧", "🏴\U000E0067\U000E0062\U000E007F", "#𝐀", "#ż", "żółć", "\u200B", "\u0007", "\u00ad",
         "\u2028", "\t", "\n", "  ", "?", "!", "…", "。", "”", "»", "(tak.)", "1.", "12)", "- ", "+", "*", ">", "|",
         "```", "~~~", "$$", ":::", "---", "=", "_", "2026", "\ufeff", "a\u0301", "\u200d", "\ud7ff", "ſ"]


def words(n=8):
    return "".join(rng.choice(WORDS) + rng.choice(["", " "]) for _ in range(rng.randint(0, n)))


def segments():
    out = []
    t = rng.choice([0, 100, 5000])
    for _ in range(rng.randint(0, 14)):
        start = t + rng.choice([0, 0, 200, 2500, 31000])
        end = start + rng.choice([0, 500, 2000, 7000, 31000, 61000])
        out.append(G.join([str(start), str(end), words(5)]))
        t = end
    return R.join(out)


CONTENTS = [
    "- Rano\n- ![[{t}]]\n- Wieczorem\n", "- ![[{t}]]\n  - stare\n", "- Dziennik\n\t- Notatka ![[{t}]]\n",
    "- [ ] Oddzwonić ![[{t}]]\n", "# Spotkanie\n\n![[{t}]]\n\nDalej tekst.\n", "Tekst\n\n![[{t}]]",
    "- a\r\n- ![[{t}]]\r\n", "- ![nagranie]({e})\n", "- ![x]({e}#t=10)\n", "- ![[{t}#t=83]]\n",
    "- ![[{t}]]\n- x\n- y\n- ![[{t}]]\n", "- [[{t}]]\n- ![[{t}]]\n", "- `![[{t}]]`\n",
    "---\ntags: głos\n---\n- ![[{t}]]\n", "- nic\n", "", "> ![[{t}]]\n> cytat\n", "1. ![[{t}]]\n2. b\n",
    "| a |\n|---|\n| ![[{t}]] |\n\n![[{t}]]\n", "```\n![[{t}]]\n```\n![[{t}]]\n", "- ![[assets/{t}]]\n",
    "* ![[{T}]]\n    * dziecko\n", "![[{t}|300]]\n\nx", "- ![[{t}]] i ![x]({e})\n",
]
TARGETS = ["Nagranie 2026-11-20 18.30.m4a", "a.ogg", "g.mp3", "n.ogg", "głos.ogg", "assets/Nagranie 1.m4a",
           "Nagranie%201.m4a", "x (1).wav", "", " ", "🦕.m4a", "Głos.OGG"]


def transcripts():
    out = []
    for _ in range(400):
        out.append(("text", R.join(words(10) for _ in range(rng.randint(0, 3)))))
    for _ in range(200):
        out.append(("ends", words(4)))
    for _ in range(500):
        out.append(("sent", F.join([segments(), str(rng.choice([60000, 30000, 0, 1000])),
                                    str(rng.choice([2000, 0, 10000])), str(rng.choice([30000, 5000, 0])),
                                    str(rng.choice([600, 20, 0, 10000])), rng.choice(["0", "1"]),
                                    rng.choice(TARGETS + ["assets/Nagranie 1 (rano).m4a", "głos#1.ogg", "a\tb[c].ogg"]),
                                    str(rng.choice([-1, 120000, 3600000, 4000000, 3599999])),
                                    str(rng.choice([0, 83400, -5, 5999, 3600000, 36000000]))])))
    for _ in range(700):
        t = rng.choice(TARGETS[:8] + ["n.ogg"])
        e = rng.choice([t.replace(" ", "%20"), t, "assets/" + t.replace(" ", "%20")])
        content = rng.choice(CONTENTS).format(t=t, e=e, T=t.upper())
        if rng.random() < 0.2:
            content = content.replace("\n", "\r\n")
        target = rng.choice([t, t, rng.choice(TARGETS)])
        near = str(rng.choice([-1, 0, 1, 2, 3, 4, 10]))
        if rng.random() < 0.5:
            out.append(("place", F.join([content, target, near, R.join(words(6) for _ in range(rng.randint(0, 2)))])))
        else:
            out.append(("ptimed", F.join([content, target, near, segments(),
                                          str(rng.choice([-1, 61000, 4000000]))])))
    return out


def corpus():
    items = kinds()
    for _ in range(1500):
        items.append(("frag", fragment()))
    for _ in range(200):
        items.append(("tfrag", F.join([str(rng.choice([-1, 0, 83000, 83500, 1234, 1, 999, 1001, 86400000, 10000])),
                                       str(rng.choice([-1, 0, 20000, 83000, 1500, 86400001]))])))
    for _ in range(200):
        items.append(("fmt", F.join([str(rng.choice([0, 7400, 83000, 725999, 3723000, -500, 36000000, 3599999,
                                                     3600000, 2 ** 40])),
                                     str(rng.choice([-1, 3600000, 3599999, 0, -5]))])))
    for _ in range(150):
        items.append(("rec", F.join([rng.choice(["Nagranie", "Recording", "Notatka: głos/ćwiczenie?", "", "  .x ",
                                                 "Aufnahme", "🦕", "a" * 300, "[[x]]#"]),
                                     rng.choice(["m4a", ".OGG", "wav", "", "..mp3", " WEBM ", "ŻÓŁW", "İ"]),
                                     str(rng.choice([2026, 1, 999, 9999])), str(rng.randint(1, 12)),
                                     str(rng.randint(1, 28)), str(rng.randint(0, 23)), str(rng.randint(0, 59))])))
    items += wavs()
    items += pcm_rows()
    items += transcripts()
    return items


def run(oracle, items):
    data = "".join(f"{mode} {inp.encode('utf-8', 'surrogatepass').hex()}\n" for mode, inp in items).encode()
    lines = subprocess.run([oracle], input=data, capture_output=True, check=True).stdout.decode().splitlines()
    assert len(lines) == len(items), (len(lines), len(items))
    return [bytes.fromhex(line) for line in lines]


def main():
    oracle = sys.argv[1]
    dump = sys.argv[2] if len(sys.argv) > 2 else None
    items = corpus()
    answers = run(oracle, items)
    if dump:
        os.makedirs(dump, exist_ok=True)
    with gzip.open(OUT, "wt", encoding="ascii", compresslevel=9) as f:
        for i, ((mode, inp), raw) in enumerate(zip(items, answers)):
            f.write(f"{mode}\t{inp.encode('utf-8').hex()}\t{hashlib.sha256(raw).hexdigest()}\n")
            if dump:
                with open(os.path.join(dump, f"{i:05}.txt"), "wb") as d:
                    d.write(raw)
    print(len(items), "inputs")


if __name__ == "__main__":
    main()

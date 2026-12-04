#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt.gz: inputs of the encryption module and what the C++ module made of them.

    python3 -I tests/oracle/generate.py <the built oracle> [<dump folder>]

The oracle is `oracle.cpp` here linked with the C++ module (see its header). Each line of the
fixture: the mode, a tab, the input as hex, a tab, the SHA-256 of the answer (the format
`oracle.cpp` and `tests/qt_oracle.rs` share). With a dump folder the answers are also written
there (`NNNN.txt`).

The corpus (seeded): `.mdenc` files — Meld Encrypt's fixtures, files written with known keys, and
mutations of both (JSON members removed, replaced by values of every type, escapes, lone
surrogates, byte order marks, keys twice, numbers in every spelling, bytes cut, inserted, flipped)
— read, opened with a key and decrypted; inline payloads of every version mutated (Base64 white
space, padding, bit flips, cuts, non-ASCII) and decrypted, their rounds read; written files and
payloads for counted random bytes; fragments found, decrypted in place and given a new password.
Rows that cost a key derivation (≥ 210 000 rounds) are few: a slow test helps no one.
"""
import base64
import gzip
import hashlib
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_oracle.txt.gz")
rng = random.Random(20261204)
F = "\x1f"

TEXT = "Zażółć gęślą jaźń 🥑\nDruga linia — [[Tajny projekt]] #sekret"
PASSWORD = "hasło-żółw 🔑"
INLINE_V0 = "+bFtH6Gldeu9TzwBrdYYND5+L1oY+xGJ2cVFPkO2x/VvKbfozgEP6uXbfh2sRxEnIxKDx7ExK/Rw/1CmI9P9Nwj5lYU7Uiec4IpZ0fF+H7qRlqk7PN59OPg="
INLINE_V1 = "J9Lef77CgY4RsRRHp4vPyJDz/2Oz8i1r1/J3DGwqzRHTlK5GEohgn68p5n0wYA8Dn9ssH8XHiknCPqkwItcRCGX85MCbmFDpag8RxRZxynopi5n6acR8z+K+gFjSmSvuWjzS4mT7hk6N"
INLINE_V2 = "RlnsQriAmH0U5/O9fiS5eb6h7YXZQH+S7KOYIBsuyi6wYRW4tDzgVE1hpbf9gvcLbUrqDLf5BRwiOyRsETstoTwyIH4Wp+p1/lQIjQqEM2rS4jtorZ1t23yv5un/V0pJc2uKDZXddWBiuzoTFfvUx/Wtd8hPwKbwRA=="
INLINE_V3 = "AQNbYAWeS1Nspelbi7JOIG57XRSQf2Bct+v9VEmfhtn+Buq5WLJoArGo6rHtagI04U4wokv4RMgLg3kQ+B4yeweYu7mW7ntkhqP+yjYe1otitOmpU6U8NCBxhlZ+xTYWrVB6D7BBeRppNBFA43qY3p/77I+Rnrg5Jg=="
FILE_V3 = ("{\n  \"version\": \"3.0\",\n  \"hint\": \"Podpowiedź: zwierzę\",\n  \"encodedData\": "
           "\"p0wpuW/0QcTXi8hsOjrSzOpy0DytLlbc8PLiNvtALLnm1b1nvQLvTkWicCP2xWvCdJbC/"
           "Q6obAw4Hl9iAsHsAbEmpTVdHp0DMYjaMoWHosXytPnYI35gS0Q=\",\n  \"kdf\": {\n    \"name\": \"PBKDF2\",\n    "
           "\"hash\": \"SHA-512\",\n    \"iterations\": 220000,\n    \"salt\": \"40ShtIjS+ZA7VMyYOnQgdw==\"\n  },\n  "
           "\"cipher\": {\n    \"name\": \"AES-GCM\",\n    \"keyLength\": 256,\n    \"iv\": \"y4JctzsdfbNkPWIr\",\n    "
           "\"tagLength\": 128\n  }\n}")
FILE_V2 = ("{\"version\":\"2.0\",\"hint\":\"stara\",\"encodedData\":\"yGbGtR/Go7PBQBOR/"
           "W69RLIPWpWy6TBQkShP+g7NT9wC3T1BAiEwSSbXs9M5WXp3Y7gZSX64SeVD0WsYAAPhjixP/"
           "S0eJYS3S3us+idQKxgrRsD3I5keVImUXikf9qyjdSuRycsm8F6OlF6TcIAj90uQKJqeffjotg==\"}")
FILE_V1 = ("{\"version\":\"1.0\",\"hint\":\"\",\"encodedData\":\"XDo5v6pEtpKur15ekESfUyV7syo2SRv2+"
           "OJ1EN1WBcPvEDZuLQQQxTz76RMNmjKumy26EJ8cE3sAcOf2fnV+2nA6ZLj5dAI5FykcLEBZaTF/"
           "zf7zRcwdk9Wx82mrT2tPghmqYtn434t7\"}")
V3_SALT = base64.b64decode("40ShtIjS+ZA7VMyYOnQgdw==")
V3_KEY = hashlib.pbkdf2_hmac("sha512", PASSWORD.encode(), V3_SALT, 220000, 32)

WORDS = ["Zażółć", "gęślą", "jaźń", "🥑", "🔐", "💡", "%%", "\"", "\\", "\t", "\n", "\r\n", "\x01", "\x1e", "\x7f",
         " ", "﻿", "ſ", "á", "[[Tajny]]", "#sekret", "<b>", "&amp;", "{}", "[]", ":", ",", " ", ""]


def text(n=6):
    return "".join(rng.choice(WORDS) + rng.choice(["", " "]) for _ in range(rng.randint(0, n)))


def hexb(b):
    return b.hex()


def rand_bytes(n):
    return bytes(rng.randrange(256) for _ in range(n))


# ---- JSON files ---------------------------------------------------------------------------------

def json_str(s):
    out = '"'
    for c in s:
        if c == '"':
            out += '\\"'
        elif c == "\\":
            out += "\\\\"
        elif ord(c) < 0x20:
            out += "\\u%04x" % ord(c)
        else:
            out += c
    return out + '"'


VALUES = ['"3.0"', '"2.0"', '"1.0"', '"4.0"', '""', '3', '3.0', 'null', 'true', '[]', '{}', '"PBKDF2"', '"SHA-512"',
          '"SHA-256"', '"AES-GCM"', '256', '256.0', '2.56e2', '128', '1.28e2', '96', '220000', '220000.0', '2.2e5',
          '220000.5', '219999', '2000000', '2000001', '-220000', '1e400', '"220000"', '"\\u0033.0"', '"\\ud800"',
          '"PBKDF\\u0032"', '"a\\u0000b"', '"40ShtIjS+ZA7VMyYOnQgdw=="', '"y4JctzsdfbNkPWIr"', '"YR=="', '"AAAA"',
          '"' + base64.b64encode(b"s" * 16).decode() + '"', '"' + base64.b64encode(b"i" * 12).decode() + '"',
          '"' + base64.b64encode(b"s" * 15).decode() + '"', '"' + base64.b64encode(b"d" * 16).decode() + '"',
          '"40ShtIjS+ZA7VMyYOnQgdw"', '" 40ShtIjS+ZA7VMyYOnQgdw=="', '"żółw"', '9007199254740993', '-0', '0.0']


def v3_members(key=V3_KEY, salt=V3_SALT, iv=b"\x00" * 12, sealed=None, iterations="220000", hint="h"):
    sealed = sealed if sealed is not None else rand_bytes(rng.choice([16, 17, 40]))
    kdf = [("name", '"PBKDF2"'), ("hash", '"SHA-512"'), ("iterations", iterations),
           ("salt", json_str(base64.b64encode(salt).decode()))]
    cipher = [("name", '"AES-GCM"'), ("keyLength", "256"), ("iv", json_str(base64.b64encode(iv).decode())),
              ("tagLength", "128")]
    return [("version", '"3.0"'), ("hint", json_str(hint)), ("encodedData", json_str(base64.b64encode(sealed).decode())),
            ("kdf", kdf), ("cipher", cipher)]


def write_json(members, pretty):
    sep, ind = (",\n", "  ") if pretty else (",", "")

    def obj(ms, level):
        if not ms:
            return "{}"
        parts = []
        for k, v in ms:
            val = obj(v, level + 1) if isinstance(v, list) else v
            parts.append((ind * (level + 1) if pretty else "") + json_str(k) + (": " if pretty else ":") + val)
        if pretty:
            return "{\n" + sep.join(parts) + "\n" + ind * level + "}"
        return "{" + sep.join(parts) + "}"
    return obj(members, 0)


def mutate_members(ms):
    ms = [(k, list(v) if isinstance(v, list) else v) for k, v in ms]
    for _ in range(rng.randint(1, 3)):
        r = rng.random()
        target = ms
        if rng.random() < 0.5:
            subs = [v for _, v in ms if isinstance(v, list)]
            if subs:
                target = rng.choice(subs)
        if not target:
            continue
        i = rng.randrange(len(target))
        if r < 0.2:
            del target[i]
        elif r < 0.6:
            target[i] = (target[i][0], rng.choice(VALUES))
        elif r < 0.7:
            target.insert(i, (rng.choice(["extra", "pepper", "Version", "hint", "version", "kdf", "salt", "iv"]),
                              rng.choice(VALUES)))
        elif r < 0.8:
            target.append(target[i])  # a key twice: the last wins
        elif r < 0.9:
            rng.shuffle(target)
        else:
            target[i] = (target[i][0], [] if rng.random() < 0.5 else [("a", "1")])
    return ms


def byte_mutation(s):
    if not s:
        return s
    r = rng.random()
    i = rng.randrange(len(s) + 1)
    if r < 0.25:
        return s[:i] + s[i + 1:]
    if r < 0.45:
        return s[:i] + rng.choice(["\"", "{", "}", ",", " ", "\\", "ż", "\n", "0", "]", "﻿"]) + s[i:]
    if r < 0.6:
        return s[:i]
    if r < 0.7:
        return "﻿" + s
    if r < 0.8:
        return s + rng.choice([" ", "\n", "x", "{}", "\x00"])
    if r < 0.9:
        return " \t\r\n" + s
    j = rng.randrange(len(s) + 1)
    return s[:min(i, j)] + s[max(i, j):]


# ---- payloads -----------------------------------------------------------------------------------

def mutate_payload(p):
    r = rng.random()
    i = rng.randrange(len(p) + 1)
    if r < 0.15:
        return p[:i] + rng.choice([" ", "\n", "\t", "\r", "\x0c", " ", "  "]) + p[i:]
    if r < 0.25:
        return p.rstrip("=")
    if r < 0.32:
        return p + "="
    if r < 0.45:
        b = bytearray((forgiving_b64(p) or b""))
        if b:
            b[rng.randrange(len(b))] ^= 1 << rng.randrange(8)
        return base64.b64encode(bytes(b)).decode()
    if r < 0.55:
        return p[:i]
    if r < 0.62:
        return p[:i] + rng.choice(["ż", "-", "_", "!", "🔑", "A", "="]) + p[i:]
    if r < 0.7:
        b = (forgiving_b64(p) or b"")
        cut = rng.randrange(len(b) + 1)
        return base64.b64encode(b[:cut]).decode()
    if r < 0.78:
        # stray bits in the last character
        return p[:-3] + rng.choice("BCDEFGH") + p[-2:] if len(p) > 3 else p
    if r < 0.85:
        return base64.b64encode(rand_bytes(rng.randrange(80))).decode()
    return p


def strict_b64(p):
    try:
        b = base64.b64decode(p, validate=True)
    except Exception:
        return None
    return b if base64.b64encode(b).decode() == p else None


def forgiving_b64(p):
    s = "".join(c for c in p if c not in " \t\n\x0c\r")
    if len(s) % 4 == 0 and s.endswith("=="):
        s = s[:-2]
    elif len(s) % 4 == 0 and s.endswith("="):
        s = s[:-1]
    if len(s) % 4 == 1 or any(c not in "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/" for c in s):
        return None
    try:
        return base64.b64decode(s + "=" * (-len(s) % 4))
    except Exception:
        return None


def derives(version, payload):
    """Would decryptPayload run PBKDF2 with ≥ 210 000 rounds?"""
    if version == 3:
        b = strict_b64(payload)
        if b is None or len(b) < 48 or b[0] != 1:
            return False
        rounds = b[1] << 16 | b[2] << 8 | b[3]
        return 220000 <= rounds <= 2000000
    if version == 2:
        b = forgiving_b64(payload)
        return b is not None and len(b) >= 48
    return False


def corpus(wkey_answers=None):
    items = []
    expensive = [0]

    def costly(n=1):
        expensive[0] += n

    # Files read.
    bases = [FILE_V1, FILE_V2, FILE_V3, "", "{}", "[]", "\"x\"", "null"]
    fixture_members = [
        ("v3", v3_members(iv=base64.b64decode("y4JctzsdfbNkPWIr"),
                          sealed=base64.b64decode("p0wpuW/0QcTXi8hsOjrSzOpy0DytLlbc8PLiNvtALLnm1b1nvQLvTkWicCP2xWvCdJbC/"
                                                  "Q6obAw4Hl9iAsHsAbEmpTVdHp0DMYjaMoWHosXytPnYI35gS0Q="),
                          hint="Podpowiedź: zwierzę")),
        ("v2", [("version", '"2.0"'), ("hint", '"stara"'), ("encodedData", json_str(INLINE_V2))]),
        ("v1", [("version", '"1.0"'), ("hint", '""'), ("encodedData", json_str(INLINE_V1))]),
    ]
    files = list(bases)
    for _ in range(1500):
        name, ms = rng.choice(fixture_members)
        files.append(write_json(mutate_members(ms), rng.random() < 0.5))
    for _ in range(600):
        files.append(byte_mutation(rng.choice(bases[:3] + files[8:200])))
    for f in files:
        items.append(("read", f))
    # Older notes decrypted (cheap: 1.0 is 1000 rounds; 2.0 only when malformed before the key).
    for f in files:
        if '"1.0"' in f and rng.random() < 0.3:
            items.append(("note", F.join([f, rng.choice([PASSWORD, "", "zły"])])))
    for f in [FILE_V3, FILE_V2]:
        items.append(("note", F.join([f, PASSWORD])))
        costly()

    # Payloads' rounds and decryption.
    fixtures = {0: INLINE_V0, 1: INLINE_V1, 2: INLINE_V2, 3: INLINE_V3}
    for _ in range(700):
        v = rng.randrange(4)
        p = fixtures[v]
        for _ in range(rng.randint(0, 2)):
            p = mutate_payload(p)
        items.append(("iter", F.join([str(rng.choice([v, v, rng.randrange(4)])), p])))
    for _ in range(1200):
        v = rng.choice([0, 0, 1, 1, 2, 3])
        p = fixtures[v]
        for _ in range(rng.randint(0, 2)):
            p = mutate_payload(p)
        read_as = v if rng.random() < 0.85 else rng.randrange(4)
        if derives(read_as, p):
            if expensive[0] > 50:
                continue
            costly()
        items.append(("dec", F.join([str(read_as), p, rng.choice([PASSWORD, PASSWORD, "", "hasło-zółw 🔑"])])))

    # Files written with a key (no derivation) — and those files mutated, opened with keys.
    wkeys = []
    for _ in range(400):
        key = rand_bytes(32) if rng.random() < 0.95 else b""
        salt = rand_bytes(rng.choice([16] * 12 + [0, 15, 17]))
        iterations = rng.choice(["220000", "220000", "300000", "2000000", "1", "0", "5000000", "4294967295"])
        wkeys.append((text(12), text(4), key, salt, iterations, str(rng.randrange(256))))
    for m, h, k, s, it, seed in wkeys:
        items.append(("wkey", F.join([m, h, hexb(k), hexb(s), it, seed])))
    written = []
    if wkey_answers:
        written = [(a, w) for a, w in zip(wkey_answers, wkeys) if a]
    okey_files = [(FILE_V3, V3_KEY, V3_SALT, "220000")] + [(a, w[2], w[3], w[4]) for a, w in written]
    for _ in range(1500):
        f, k, s, it = rng.choice(okey_files)
        if rng.random() < 0.4:
            f = byte_mutation(f)
        if rng.random() < 0.15:
            k = rand_bytes(32)
        if rng.random() < 0.1:
            s = rand_bytes(16)
        if rng.random() < 0.1:
            it = rng.choice(["220001", "219999", "0"])
        if rng.random() < 0.03:
            k = b""
        items.append(("okey", F.join([f, hexb(k), hexb(s), it])))
    for f in ["", "{", FILE_V1, "[1]", write_json(mutate_members(fixture_members[0][1]), True)]:
        items.append(("okey", F.join([f, hexb(V3_KEY), hexb(V3_SALT), "220000"])))

    # Opened with a password: refused before a derivation, or few.
    for f in files[8:60]:
        items.append(("open", F.join([f, "p", str(rng.randrange(256))])))
    for f, p in [(FILE_V3, PASSWORD), (FILE_V3, "nie to"), (FILE_V1, PASSWORD), ("", "nowe")]:
        items.append(("open", F.join([f, p, str(rng.randrange(256))])))
        costly(2)

    # Written with a password and counted random bytes (one derivation each).
    for _ in range(20):
        items.append(("encp", F.join([text(10), rng.choice([PASSWORD, "", "🔑", "żółw"]), str(rng.randrange(256)),
                                      rng.choice(["220000", "220001", "0", "1", "2000001", "219999", "300000"])])))
        costly()
    for _ in range(12):
        items.append(("wpw", F.join([text(10), rng.choice([PASSWORD, "", "żółw"]), text(3), str(rng.randrange(256)),
                                     rng.choice(["220000", "0", "300000"])])))
        costly()
    for _ in range(15):
        hint = rng.choice(["", "pies", "z 🔐", "💡", "dwie\nlinie", "a\rb", "żółw \"cytat\""])
        items.append(("fenc", F.join([text(8), rng.choice([PASSWORD, "p"]), hint, rng.choice(["0", "1"]),
                                      str(rng.randrange(256))])))
        costly()

    # Fragments of a note: v1 and v0 (cheap to open; a new password costs one derivation).
    frags = [f"%%🔐α {INLINE_V1} 🔐%%", f"🔐 {INLINE_V0} 🔐", f"%%🔐 💡pies💡{INLINE_V0} 🔐%%", f"🔐α 💡x💡{INLINE_V1} 🔐"]
    for _ in range(40):
        note = rng.choice(["", "Przed\r\n", "- Bank: ", "żółw "]) + rng.choice(frags) + rng.choice(
            ["", " po\r\n", "\n- Inne", " i " + rng.choice(frags)])
        password = rng.choice([PASSWORD, PASSWORD, "zły"])
        if password == PASSWORD:
            costly()
        items.append(("frag", F.join([note, rng.choice(["0", "0", "1", "2"]), password, rng.choice(["nowe", ""]),
                                      rng.choice(["", "nowa", "zła 💡", "a\nb"]), str(rng.randrange(256))])))
    return items, wkeys, expensive[0]


def run(oracle, items):
    data = "".join(f"{mode} {inp.encode('utf-8').hex()}\n" for mode, inp in items).encode()
    lines = subprocess.run([oracle], input=data, capture_output=True, check=True).stdout.decode().splitlines()
    assert len(lines) == len(items), (len(lines), len(items))
    return [bytes.fromhex(line) for line in lines]


def main():
    oracle = sys.argv[1]
    dump = sys.argv[2] if len(sys.argv) > 2 else None
    global rng
    items, wkeys, _ = corpus()
    answers = run(oracle, items)
    wkey_answers = [a.decode("utf-8") for (m, _), a in zip(items, answers) if m == "wkey"]
    rng = random.Random(20261204)
    items, _, expensive = corpus(wkey_answers)
    answers = run(oracle, items)
    if dump:
        os.makedirs(dump, exist_ok=True)
    with gzip.open(OUT, "wt", encoding="ascii", compresslevel=9) as f:
        for i, ((mode, inp), raw) in enumerate(zip(items, answers)):
            f.write(f"{mode}\t{inp.encode('utf-8').hex()}\t{hashlib.sha256(raw).hexdigest()}\n")
            if dump:
                with open(os.path.join(dump, f"{i:05}.txt"), "wb") as d:
                    d.write(raw)
    print(len(items), "inputs,", expensive, "with a key derivation")


if __name__ == "__main__":
    main()

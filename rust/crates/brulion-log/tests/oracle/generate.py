#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt: inputs of the log module and what the C++ module made of them.

    TZ=Europe/Warsaw python3 -I tests/oracle/generate.py <the built oracle> [<dump folder>]

The oracle is `oracle.cpp` here linked with the C++ module (see its header). Each line of the
fixture: the mode, a tab, the input as hex, a tab, the SHA-256 of the answer (the format
`oracle.cpp` and `tests/qt_oracle.rs` share). With a dump folder the answers are also written
there (`NNNN.txt`) to compare by eye.

The corpus (seeded): the C++ tests' inputs, log files made of good and broken lines, time
stamps around the zone's changes, texts with secrets for the redaction, sizes and categories.
"""
import hashlib
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_oracle.txt")
rng = random.Random(20261204)
F = "\x1f"

POLISH = ["zażółć", "gęślą", "jaźń", "Źdźbło", "ŁÓDŹ", "ąćęłńóśźż", "🦕", "😀", "a\u0301", "ſ", "\u212a"]
CATEGORIES = ["brulion.sync", "brulion.sync.webdav", "brulion.synchronous", "brulion.net", "qt.network.ssl",
              "qt.networkx", "brulion.vault", "brulion.workspace", "brulion.index", "brulion.reminders",
              "brulion.notify.android", "brulion.io", "brulion.app", "brulion.android", "brulion", "brulionx",
              "qml", "default", "", "brulion.", ".brulion", "BRULION.SYNC", "brulion.sync.", "log"]

STAMPS = ["2026-10-18 14:03:22.517", "2026-03-29 02:30:00.000", "2026-03-29 01:59:59.999",
          "2026-03-29 03:00:00.000", "2026-10-25 02:30:00.000", "2026-10-25 01:59:59.999",
          "2026-10-25 03:00:00.000", "2024-02-29 12:00:00.000", "2026-02-29 12:00:00.000",
          "0000-01-01 00:00:00.000", "0001-01-01 00:00:00.000", "1969-12-31 23:59:59.999",
          "1970-01-01 01:00:00.000", "9999-12-31 23:59:59.999", "2026-13-45 99:99:99.999",
          "2026-10-18 24:00:00.000", "2026-10-18 23:60:00.000", "2026-10-18 23:59:60.000",
          "2026-1-18 14:03:22.5170", "2026-10-18  4:03:22.517", "2026-10-18 14:03:22,517",
          "2026-10-18T14:03:22.517", " 2026-10-18 14:03:22.51", "+026-10-18 14:03:22.517",
          "-001-10-18 14:03:22.517", "2026-10-18 14:03:22.5 7", "2026-10-18 14:03:2 .517",
          "２026-10-18 14:03:22.517", "2026-10-18 14:03:22.517 ", "1916-05-01 00:00:00.000",
          "1945-04-02 02:30:00.000", "1981-03-29 01:30:00.000", "2100-03-28 02:30:00.000"]


def stamp():
    r = rng.random()
    if r < 0.6:
        return "%04d-%02d-%02d %02d:%02d:%02d.%03d" % (rng.randint(1900, 2100), rng.randint(1, 12), rng.randint(1, 28),
                                                       rng.randint(0, 23), rng.randint(0, 59), rng.randint(0, 59),
                                                       rng.randint(0, 999))
    if r < 0.9:
        return rng.choice(STAMPS)
    return mutate(rng.choice(STAMPS))


def message():
    parts = []
    for _ in range(rng.randint(0, 6)):
        r = rng.random()
        if r < 0.4:
            parts.append(rng.choice(POLISH))
        elif r < 0.55:
            parts.append(rng.choice(["\t", "\n", "\r\n", "\r", "\n\t", " "]))
        elif r < 0.7:
            parts.append(rng.choice(["(previous message repeated 3 more times)", "(previous message repeated  36 more times)",
                                     "(previous message repeated +2 more times)", "(previous message repeated 0 more times)",
                                     "(previous message repeated -4 more times)", "(previous message repeated x more times)",
                                     "(previous message repeated 99999999999 more times)", "=== session start: x ===",
                                     "=== session end ==="]))
        else:
            parts.append(rng.choice(["#42 PUT Dziennik/2026-10-18.md failed: HTTP 423", "ok", "a\tb", "x", "Brak sieci"]))
    return "".join(parts)


def line():
    r = rng.random()
    if r < 0.75:
        return "%s\t%s\t%s\t%s" % (stamp(), rng.choice("DIWEFIWQx"), rng.choice(CATEGORIES), message())
    if r < 0.85:
        return "\t" + message()
    return mutate("%s\t%s\t%s\t%s" % (stamp(), rng.choice("DIWEF"), rng.choice(CATEGORIES), message()))


def log_file():
    text = "\n".join(line() for _ in range(rng.randint(0, 12)))
    if rng.random() < 0.3:
        text += "\n"
    if rng.random() < 0.1:
        text = "\ufeff" + text
    if rng.random() < 0.2:
        text = text.replace("\n", "\r\n")
    return text


TOKENS = ["\t", "\n", "\r\n", " ", "-", ".", ":", "@", "=", "\"", "'", "\\", "&", "?", ";", ",", "#", "/", "[", "]",
          "*", "***", "ż", "🦕", "\x00", "\ufeff", "0", "9", "A", "\u212a", "ſ"]


def mutate(text, times=None):
    chars = list(text)
    for _ in range(times if times is not None else rng.randint(1, 3)):
        op = rng.randrange(4)
        if not chars:
            chars = list(rng.choice(TOKENS))
            continue
        i = rng.randrange(len(chars))
        if op == 0:
            del chars[i]
        elif op == 1:
            chars.insert(i, rng.choice(TOKENS))
        elif op == 2:
            chars[i:i] = chars[i:i + rng.randint(1, 4)]
        else:
            chars = chars[:i]
    return "".join(chars)


REDACT = [
    "PUT https://jan:tajne@chmura.example.pl/remote.php/dav/files/jan/Brulion/Zażółć.md failed: HTTP 500",
    "GET http://:hasło@[::1]:8080/dav ok", "https://user%40firma:p%C3%B3l@host/", "webdav://jan@host/x",
    "Authorization: Basic amFuOnRham5l", "authorization:Bearer abc.def",
    "PROPFIND /dav\nAuthorization: Basic amFuOnRham5l\nDepth: 1",
    "QList(std::pair(\"Authorization\",\"Basic amFuOnRham5l\"), std::pair(\"X-Requested-With\",\"XMLHttpRequest\"))",
    "{\"authorization\":\"Bearer eyJhbGciOi.eyJzdWIi.c2lnbmF0dXJl\"}", "X-API-Key: k3yS3cr3t-Syncthing",
    "Cookie: oc_sessionPassphrase=abc; nc_session_id=def", "Set-Cookie: nc_token=xyz; path=/; HttpOnly",
    "sent Bearer abcdefghijkl to the server", "token Basic amFuOnRham5l==, then",
    "GET https://host/index.php?token=abc&x=1&access_token=q failed", "https://host/cb?code=12345&state=ok",
    "{\"appPassword\":\"AbCdE-FgHiJ-KlMnO-PqRsT-UvWxY\"}", "użyj AbCdE-FgHiJ-KlMnO-PqRsT-UvWxY w Brulionie",
    "password=Zażółć gęślą", "user=jan, password=Zażółć gęślą, folder=Brulion",
    "{\"password\": \"Zażółć\", \"user\": \"jan\"}", "{\"secret\":\"a\\\"b\",\"x\":1}",
    "app_password=abc nc_session_id=def", "api_key = abcdef", "sid=12345",
    "token eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U done",
    "hasło aplikacji: nie zapisano", "Notatka: Zakupy na jutro", "keyboard=pl", "monkey=1", "passage of time",
    "author=Jan Kowalski", "Dziennik/2026-10-18.md", "ab-cd", "12345-6789-abcde",
    "#42 ok in 14.2 s (edit): up 3, down 1 | remote 8.4 s (41 folders, 3120 files, 1.4 MB) · PROPFIND 41",
    "PROPFIND https://chmura.example.pl/remote.php/dav/files/jan/ -> 207", "kontakt: jan@example.com",
    "=== session start: Brulion 0.2.1 (linux), pid 12, UTC+02:00 ===", "Basic auth failed", "",
    "password=\ufffd ab\x00cd", "=", "://@", "\"password\":\"", "PAſſWORD=x", "\u212aey=1 token=***", "password=***",
    "password = ***", "password =  *** x", "password= **x", "a.token=1", "?a.token=1", "x-auth-token: 1",
    "my-cookie: 1", "_cookie: 1", "Proxy-Authorization:x", "abcde-fghij-klmno-pqrst-uvwxyz",
    "aabcde-fghij-klmno-pqrst-uvwxy", "ąbcde-fghij-klmno-pqrst-uvwxy", "abcde-fghij-klmno-pqrst-uvwxy-",
    "xeyJabcd.abcd.x", "_eyJabcd.abcd.x", "żeyJabcd.abcd.x", "ŻBasic abcdefgh", "Basic\tabcdefgh", "BasicX abcdefgh",
    "basic abcdefghij", "1http://a:b@c", "ż://a:b@c", "żhttp://a:b@c", "_http://a:b@c", "h\u212at://a@b",
    "session-id=1", "SESSION_ID=1", "credentials=1", "credential=1", "passwd:1", "\"pwd\"\t:\t\"x\"",
    "\"pass\" , \"x\"", "(\"Cookie\", \"a=b\")", "&code=1", ";sig=1", "&sigs=1", "?passs=1",
]

SECRETS = [
    ["Zażółć-Gęślą-Jaźń-42!", "a Zażółć-Gęślą-Jaźń-42! b Za%C5%BC%C3%B3%C5%82%C4%87-G%C4%99%C5%9Bl%C4%85-Ja%C5%BA%C5%84-42%21 "
     "c za%c5%bc%c3%b3%c5%82%c4%87-g%c4%99%c5%9bl%c4%85-ja%c5%ba%c5%84-42%21 d WmHFvMOzxYLEhy1HxJnFm2zEhS1KYcW6xYQtNDIh"],
    ["abc", "abc abc"], ["sekret-1234", "sekret-1234 sekret-12345"], ["abcd", "abcde", "abcdef abcd abcde"],
    ["ABCD", "abcd ABCD QUJDRA=="], ["🦕🦕", "🦕🦕 %F0%9F%A6%95%F0%9F%A6%95"], ["🦕", "🦕 x"], ["a b", "a b a%20b"],
    ["password=tajne", "password=tajne"], ["tajne", "https://jan:tajne@host"], ["x", "y"],
]


def corpus():
    items = []
    # The C++ tests' texts.
    items.append(("lines", "\ufeffgarbage before\r\n2026-10-18 14:03:22.517\tI\tbrulion.app\tstart\r\n\tcontinued\r\n"
                  "not a header line\n2026-13-45 99:99:99.999\tI\tbad\ttime\n\n2026-10-18 14:03:23.000\tQ\tbrulion.app\t"
                  "bad level\n2026-10-18 14:03:24.000\tW\tbrulion.sync\ttruncated la"))
    items.append(("lines", "2026-10-18 14:03:22.517\tW\tbrulion.sync\tBrak sieci\n"
                  "2026-10-18 14:05:01.002\tW\tbrulion.sync\t(previous message repeated 36 more times)"))
    items.append(("lines", "2026-10-17 09:00:00.000\tI\tbrulion.app\t=== session end ===\n"
                  "2026-10-17 10:00:00.000\tI\tbrulion.app\t=== session start: Brulion (old), pid 1, UTC+02:00 ===\n"
                  "2026-10-17 10:05:00.250\tW\tbrulion.sync\t#7 no answer from the server for 20 s\n"))
    items.append(("lines", ""))
    items.append(("lines", "\ufffd\ufffd broken \ufffd"))
    for _ in range(700):
        items.append(("lines", log_file()))
    for _ in range(300):
        fields = [str(rng.choice([0, 1, -1, 1792326202517, 1774747800000, rng.randint(-10**12, 4 * 10**12)])),
                  rng.choice("DIWEF"), rng.choice(CATEGORIES), message(),
                  str(rng.choice([1, 0, -3, 2, 37, 2147483647, rng.randint(1, 100)])),
                  str(rng.choice([0, 1792326301002, rng.randint(0, 4 * 10**12)]))]
        items.append(("format", F.join(fields)))
    for s in STAMPS:
        items.append(("time", s))
    for _ in range(400):
        items.append(("time", stamp()))
    for v in [0, -1, 1, 1774745999999, 1774746000000, 1761353999999, 1761354000000, 1761357600000, -62135596800000,
              -62135596800001, 253402300799999, 253402300800000, -2208988800000, -62167219200000, -62198755200001,
              -100000000000000, 315537897600000, 253402300800000 + 86400000 * 400, 10**15, -10**15, -62135596800000 - 3600000]:
        items.append(("ms", str(v)))
    for _ in range(200):
        items.append(("ms", str(rng.randint(-62135596800000, 253402300799999))))
    for text in REDACT:
        items.append(("redact", text))
        for _ in range(6):
            items.append(("redact", mutate(text)))
    for _ in range(600):
        items.append(("redact", "".join(rng.choice(REDACT[:40] + TOKENS + POLISH) for _ in range(rng.randint(1, 8)))))
    for unit in ["a.", "a-", "ab+cd.ef-", "x://a ", "eyJab-", "token-", "&token", "\"token\"", "cookie ", "abcde-",
                 "Basic ", "@", "="]:
        items.append(("redact-repeat", F.join([unit, str(2000 // len(unit)), " password=tajne https://a:b@c"])))
    for s in SECRETS:
        items.append(("secrets", F.join(s)))
        items.append(("secrets", F.join(s[:-1] + [mutate(s[-1])])))
    for v in [0, -5, 312, 1023, 1024, 1280, 14200, 185000, 3720000, 2 * 1024**3, 1048575, 1048576, 1073741823,
              1073741824, 999, 1000, 59999, 60000, 3599999, 3600000, 59950, 9950, 1050, 1150, 2**62, -2**63,
              1024 * 1024 * 1.25, 1024 * 1.05]:
        items.append(("size", str(int(v))))
    for _ in range(200):
        items.append(("size", str(rng.choice([rng.randint(0, 10**4), rng.randint(0, 10**7), rng.randint(0, 10**13)]))))
    for c in CATEGORIES:
        items.append(("group", c))
        items.append(("group", mutate(c)))
    for k in [3990, 3999, 4000, 4001, 4010]:
        for tail in ["", "😀", "😀😀", "ż", "a😀"]:
            items.append(("truncate", F.join(["a", str(k), tail])))
            items.append(("truncate", F.join(["😀", str(k // 2), tail])))
    for name in ["debug", "INFO", "Warning", "error", "fatal", "nope", "", "warnıng", "ınfo", "FATAL "]:
        items.append(("level", name))
    return [(m, t.encode("utf-8", "surrogatepass")) for m, t in items]


def main():
    oracle = sys.argv[1]
    dump = sys.argv[2] if len(sys.argv) > 2 else None
    items = corpus()
    data = "".join(f"{mode} {inp.hex()}\n" for mode, inp in items).encode()
    env = dict(os.environ, TZ="Europe/Warsaw")
    lines = subprocess.run([oracle], input=data, capture_output=True, check=True, env=env).stdout.decode().splitlines()
    assert len(lines) == len(items), (len(lines), len(items))
    if dump:
        os.makedirs(dump, exist_ok=True)
    with open(OUT, "w", encoding="ascii") as f:
        for i, ((mode, inp), answer) in enumerate(zip(items, lines)):
            raw = bytes.fromhex(answer)
            f.write(f"{mode}\t{inp.hex()}\t{hashlib.sha256(raw).hexdigest()}\n")
            if dump:
                with open(os.path.join(dump, f"{i:04}.txt"), "wb") as d:
                    d.write(raw)
    print(len(items), "inputs")


if __name__ == "__main__":
    main()

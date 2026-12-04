#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt: inputs of the webpicture module and what the C++ module (and the
QUrl under it) made of them.

    python3 -I tests/oracle/generate.py <the built oracle> [<dump folder>]

The oracle is `oracle.cpp` here linked with the C++ module (see its header). Each line of the
fixture: the mode, a tab, the input as hex, a tab, the SHA-256 of the answer (the format
`oracle.cpp` and `tests/qt_oracle.rs` share). With a dump folder the answers are also written
there (`NNNN.txt`).

The corpus (seeded): the C++ tests' URLs, hosts, redirects and bytes; URLs made of generated
parts (schemes, user info, hosts in every form — names, Polish and other IDN names under
whitelisted and other top-level domains, IPv4 in inet_aton's forms, IPv6, broken ones —, ports,
paths, queries, fragments with escapes good and bad); each also mutated.
"""
import base64
import hashlib
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_oracle.txt")
rng = random.Random(20261204)
F = "\x1f"

TEST_URLS = [
    "https://example.com/a.png", "http://example.com/a", "HTTPS://Example.com/zdjęcie.jpg",
    "https://cdn.example.pl/img?id=3&w=200", "https://przykład.pl/źdźbło żółw.png", "  https://example.com/a.png ",
    "https:///a.png", "assets/a.png", "file:///etc/passwd", "data:image/png;base64,AAAA", "ftp://example.com/a.png",
    "javascript:alert(1)", "", "https://", "https://example.com/photos/kot.png", "https://example.com/Kot.JPEG",
    "https://example.com/kot.jpg", "https://example.com/image/12345", "https://example.com/thumb.php?id=4",
    "https://example.com/%C5%BC%C3%B3%C5%82w%20na%20pla%C5%BCy.jpg", "https://example.com/galeria/zdjęcie/",
    "https://example.com/", "https://example.com", "https://example.com/a%3Ab%7Cc%23d.png",
    "https://example.com/..hidden.png", "https://example.com/a%2F..%2Fb.png", "https://example.com/a/b/kot.png?x=1",
    "https://example.com/%C5%BC%C3%B3%C5%82w.jpg", "https://zdjęcia.przykład.pl/kot.png", "http://nas.example.com/żółw.png",
    "http://zdjęcia.lan.example.pl/a.png", "http://example.locally.pl/a.png", "http://100.63.255.255/a.png",
    "http://100.128.0.1/a.png", "http://[2001:db8::fec0]/a.png", "http://nas/zdjęcie.jpg",
    "http://drukarka-żółta:631/a.png", "http://nas.lan/żółw.png", "http://drukarka.local/status.png",
    "http://Drukarka.LOCAL./status.png", "http://router.home.arpa/a.png", "http://grafana.internal/a.png",
    "http://fritz.box/a.png", "http://100.101.102.103:5000/webapi/a.png", "http://100.100.100.100/a.png",
    "http://100.127.255.254/a.png", "http://[::ffff:100.64.0.1]/a.png", "http://[fec0::1]/a.png",
    "http://[feff::1]/a.png", "http://93.184.216.34/a.png", "http://[2606:2800:220:1::1]/a.png",
    "http://172.15.0.1/a.png", "http://172.32.0.1/a.png", "http://localhost:631/admin", "http://LOCALHOST./a.png",
    "http://drukarka.localhost/a.png", "http://localhost.example.com/a.png", "http://127.0.0.1:8080/a.png",
    "http://127.8.9.10/a.png", "http://127.1/a.png", "http://2130706433/a.png", "http://10.1.2.3/a.png",
    "http://172.31.255.1/a.png", "http://192.168.1.1/cgi-bin/reboot?x=1", "http://169.254.169.254/latest/meta-data",
    "http://0.0.0.0:8000/a.png", "http://0.1.2.3/a.png", "http://[::1]:8080/a.png", "http://[::]/a.png",
    "http://[fe80::1]/a.png", "http://[fd12:3456::1]/a.png", "http://[::ffff:127.0.0.1]/a.png",
    "http://[::ffff:192.168.0.10]/a.png", "https://cdn.example.org/ą.png", "http://evil.example/kot.png",
    "http://192.168.0.1/reset", "http://[::1]/x", "https://169.254.169.254/x", "http://drukarka.local/status",
    "https://nas/zdjęcie.jpg", "https://100.101.102.103/x", "http://192.168.1.5/f/zdjęcie.jpg",
    "https://example.com/kot.png?x", "https://example.com/zmienny", "https://example.com/zdjęcie-0.png",
]

SCHEMES = ["http", "https", "HTTP", "Https", "ftp", "file", "h2", "x-y.z+w", "1http", "ht tp", "", "żttp"]
HOSTS = ["example.com", "Example.COM", "przykład.pl", "PRZYKŁAD.PL", "przykład.com", "przykład.de", "przykład.xyz",
         "przykład.example", "żółw.de", "straße.de", "ŁÓDŹ.pl", "ΑΒΓ.gr", "пример.рф", "xn--p1ai", "пример.xn--p1ai",
         "xn--przykad-rjb.pl", "xn--przykad-9ib.pl", "xn--zz.pl", "ex_c.com", "ex-.com", "-ex.com", "ex..com",
         ".ex.com", "ex.com.", "localhost", "LOCALHOST.", "a b", "ex%41.com", "ex%2E.com", "ex%zz.com", "ex%C5%BC.pl",
         "127.1", "0x7f.1", "010.1", "2130706433", "256.1.1.1", "1.2.3.4.5", "1.2.3", "0", "4294967295", "4294967296",
         "[::1]", "[::]", "[2001:DB8::0:1]", "[::ffff:100.64.0.1]", "[fe80::1%25eth0]", "[fe80::1%eth0]", "[1.2.3.4]",
         "[::1", "::1", "[v1.x]", "[::%3A1]", "a­b.pl", "a​b.pl", "ąę́.pl", "á.pl", "́a.pl",
         "ⓐ.com", "ｅｘ.com", "a!b.pl", "a!b.żó", "x" * 64 + ".com", "ż" * 30 + ".pl", "", "@", "a@b", "ü.com",
         "é.xyz", "ß.com", "ς.gr", "a‍b.pl", "ab‌.pl"]
USERINFO = ["", "", "", "jan@", "jan:tajne@", ":hasło@", "user%40firma:p%C3%B3l@", "a b@", "a:b:c@", "ż@"]
PORTS = ["", "", "", ":80", ":8080", ":", ":65535", ":65536", ":99999", ":x", ":18446744073709551617", ":-1"]
PATHS = ["", "/", "/a.png", "/zdjęcie.jpg", "/źdźbło żółw.png", "/%41%7e%c5%bc%2F%2f", "/%41%7e%c5%bc%2F%2f%zz",
         "/a\"<>\\^`{|}", "/a+b;c=d,e!f$g&h'i(j)k*l", "/[a]", "/../a/./b", "/a%20b", "/%e2%82", "/%", "/%2",
         "/a%2Fb/c%2fd.png", "/a@b:c/d", "//x", "/a\tb", "/\x01", "/%00%1f%7f", "/%ef%bf%bf", "/%ed%a0%80",
         "/%f0%9f%a6%95.png", "/🦕.png", "/kot.JPEG", "/thumb.php", "/a.b.c", "/.png", "/...png", "/a/", "a"]
QUERIES = ["", "", "?", "?x=1", "?a b", "?ż=ł", "?%41%zz", "?#", "?a?b"]
FRAGMENTS = ["", "", "#", "#x", "#a b", "#ż", "#%7e", "#a#b"]


def gen_url():
    s = rng.choice(SCHEMES)
    out = (s + ":" if s or rng.random() < 0.5 else "")
    if rng.random() < 0.9:
        out += "//" + rng.choice(USERINFO) + rng.choice(HOSTS) + rng.choice(PORTS)
    out += rng.choice(PATHS) + rng.choice(QUERIES) + rng.choice(FRAGMENTS)
    if rng.random() < 0.1:
        out = rng.choice([" ", "\t", " ", "\n"]) + out + rng.choice([" ", ""])
    return out


TOKENS = ["%", "%2", "%41", "%c5", "%C5%BC", "/", ":", "@", "[", "]", "?", "#", " ", "ż", "\\", ".", "-", "xn--"]


def mutate(text):
    chars = list(text)
    for _ in range(rng.randint(1, 2)):
        if not chars:
            chars = list(rng.choice(TOKENS))
            continue
        i = rng.randrange(len(chars))
        op = rng.randrange(3)
        if op == 0:
            del chars[i]
        elif op == 1:
            chars[i:i] = list(rng.choice(TOKENS))
        else:
            chars[i:i] = chars[i:i + rng.randint(1, 4)]
    return "".join(chars)


def png():
    return base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR42mNgAAIAAAUAAen63NgAAAAASUVORK5CYII=")


BYTES = [
    png(), b"\xff\xd8\xff\xe0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00", b"GIF89a\x01\x00\x01\x00",
    b"GIF87a....", b"RIFF\x10\x00\x00\x00WEBPVP8 ", b"RIFF\x10\x00\x00\x00WAVEfmt ",
    b"BM\x46\x00\x00\x00\x00\x00\x00\x00\x36\x00\x00\x00" + b"\x28" + b"\x00" * 11,
    b"BMW is a car brand, not a picture", b"\x00\x00\x01\x00\x01\x00" + b"\x10" * 20,
    b"\x00\x00\x01\x00\x00\x00" + b"\x10" * 20,
    b"\x00\x00\x00\x1cftypavif\x00\x00\x00\x00avifmif1miaf", b"\x00\x00\x00\x1cftypmif1\x00\x00\x00\x00mif1avifmiaf",
    b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom", b"\x00\x00\x00\x08ftypavif",
    b"\xff\xff\xff\xffftypisom\x00\x00\x00\x00isomavis",
    b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>", b"\xef\xbb\xbf  <?xml version=\"1.0\"?>\n<svg/>",
    b"<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\"><svg/>", b"<!DOCTYPE html><html><body>Zaloguj</body></html>",
    b"<?xml version=\"1.0\"?><html><svg/></html>", b"{\"error\":\"not found\"}", b"", b"\x89PNG", b"<!-- c --><SVG/>",
    b"\t\n<svg", b" " * 4100 + b"<svg/>", b"<?xml?>" + b"x" * 5000 + b"<svg/>", b"<?XML?><Html><svg>",
]


def corpus():
    items = []
    urls = TEST_URLS + [gen_url() for _ in range(1500)]
    urls += [mutate(rng.choice(urls)) for _ in range(800)]
    for u in urls:
        items.append(("web", u))
        items.append(("url", u))
    hosts = [h.strip("[]") for h in HOSTS] + ["", " nas ", "[::1]", "[", "]", "1.2.3.4.", "LOCALHOST.", "a..", "..",
                                              "fe80::1%eth0", "::ffff:10.0.0.1", "::10.0.0.1", "::0.0.0.0",
                                              "fc00::", "fbff::", "fe7f::", "febf::", "ff00::", "100.64.0.0",
                                              "100.127.255.255", "169.254.0.0", "169.253.255.255", "192.167.1.1",
                                              "0.0.0.0", "1.0.0.0", "nas.home", "a.home.arpa", "home.arpa",
                                              "x.corp", "x.private", "x.localdomain", "x.fritz.box", "fritz.box.pl",
                                              "x.intranet", "Ünicode", "żółw", "ЛОКАЛ.local"]
    for h in hosts:
        items.append(("host", h))
    for _ in range(600):
        a, b = rng.choice(urls), rng.choice(urls)
        items.append(("redirect", a + F + b))
    for data in BYTES:
        items.append(("sniff", data))
        for _ in range(4):
            d = bytearray(data)
            if d:
                i = rng.randrange(len(d))
                d[i:i + 1] = bytes([rng.randrange(256)]) if rng.random() < 0.5 else b""
            items.append(("sniff", bytes(d)))
    out = []
    for m, t in items:
        out.append((m, t if isinstance(t, bytes) else t.encode("utf-8")))
    return out


def main():
    oracle = sys.argv[1]
    dump = sys.argv[2] if len(sys.argv) > 2 else None
    items = corpus()
    data = "".join(f"{mode} {inp.hex()}\n" for mode, inp in items).encode()
    lines = subprocess.run([oracle], input=data, capture_output=True, check=True).stdout.decode().splitlines()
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

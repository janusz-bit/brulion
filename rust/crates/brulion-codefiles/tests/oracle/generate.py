#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt: inputs of the codefiles module and what the C++ module made of them.

    python3 -I tests/oracle/generate.py <the built oracle> [<dump folder>]

The oracle is `oracle.cpp` here linked with the C++ module (see its header). Each line of the
fixture: the mode, a tab, the input as hex, a tab, the SHA-256 of the answer (positions in UTF-16
units; `tests/qt_oracle.rs` converts its byte offsets). With a dump folder the answers are also
written there (`NNNN.txt`).

The corpus (seeded): paths and queries for the matcher and the index (Polish, camelCase, digits,
emoji, separators, garbage), rg --json lines and git grep output, searches literal and regular,
file links, text shapes, paths' languages, mentions with carets everywhere, messages, dropped
files, review comments, and lines of code in every language (the C++ tests' rows, then soups of
each language's tokens), each also mutated.
"""
import hashlib
import json
import os
import random
import re
import subprocess
import sys
import base64

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_oracle.txt")
REPO = os.path.normpath(os.path.join(HERE, "..", "..", "..", "..", ".."))
rng = random.Random(20261204)
F = "\x1f"

SEGMENTS = ["src", "app", "qml", "Main.qml", "main.cpp", "Żółw.md", "zolw.md", "README", "readme.md", "CMakeLists.txt",
            "fooBar2Baz.ts", "a_b-c.d", "🦕.png", "ŁÓDŹ", "x", "build", ".hidden", "node_modules", "dziennik",
            "2026-11-15.md", "UPPER_CASE.h", "camelCase.js", "Ünicode", "a b.txt", "docs", "tests", "ab", "a",
            "core", "util", "very_long_name_" * 3, "ç", "ı", "İ", "ß", "ﬁle"]
QUERIES = ["", "main", "mainqml", "zolw", "ŻÓŁW", "m q", "src/", "s/m", "fbb", "FooBar", "2b", "readme", "x", "🦕",
           "ldz", "ab", "a/b", "doc", "tst", "zz", "c", "cmake", "Main", "ı", "i", "ss", "fi", "q" * 65, "ż"]


def path():
    return "/".join(rng.choice(SEGMENTS) for _ in range(rng.randint(1, 4)))


TOKENS = ["\n", "\t", " ", "-", "/", "\\", ":", "@", "#", "\"", "'", "`", "(", ")", "[", "]", "{", "}", "ż", "😀",
          "\u0301", ".", ",", "0", "9", "A", "_", "$", "%", "<", ">", "=", "*"]


def mutate(text):
    chars = list(text)
    for _ in range(rng.randint(1, 3)):
        if not chars:
            chars = list(rng.choice(TOKENS))
            continue
        i = rng.randrange(len(chars))
        op = rng.randrange(4)
        if op == 0:
            del chars[i]
        elif op == 1:
            chars.insert(i, rng.choice(TOKENS))
        elif op == 2:
            chars[i:i] = chars[i:i + rng.randint(1, 5)]
        else:
            chars = chars[:i]
    return "".join(chars)


def opts():
    # (No pattern invalid on its own: PCRE2 and fancy-regex read such ones differently once wrapped.)
    pattern = rng.choice(["żółw", "a", "foo", "Foo", "a.b", "a+", "(x)", "\\bfoo\\b", "[a-z]+", "ż+", "x*", "^a", "a$",
                          "Ł", "it's", "😀", "a|b", "\\d+", ""])
    return [pattern, rng.choice("01"), rng.choice("01"), rng.choice("01")]


def rg_line():
    text = rng.choice(["foo bar żółw\n", "a" * 450 + " foo\n", "😀 foo 😀\n", "x\r\n", "", "ż" * 300 + "foo" + "ż" * 300])
    b = text.encode()
    sub = []
    for _ in range(rng.randint(0, 3)):
        s = rng.randint(-2, len(b) + 2)
        sub.append({"match": {"text": "x"}, "start": s, "end": s + rng.randint(-1, 6)})
    path_obj = rng.choice([{"text": path()}, {"bytes": base64.b64encode(path().encode()).decode()},
                           {"text": "../x"}, {"bytes": "!!!"}, {}])
    lines_obj = rng.choice([{"text": text}, {"bytes": base64.b64encode(b + b"\xff").decode()}])
    msg = {"type": rng.choice(["match", "match", "begin", "end", "summary"]),
           "data": {"path": path_obj, "lines": lines_obj, "line_number": rng.choice([1, 7, 0, -1, 2.0, 2.5, "3"]),
                    "submatches": sub}}
    out = json.dumps(msg, ensure_ascii=rng.random() < 0.5)
    if rng.random() < 0.15:
        out = mutate(out)
    return out.encode()


def git_grep():
    recs = []
    for _ in range(rng.randint(0, 4)):
        p = rng.choice([path(), "", "../x", "a\x00b"])
        line = rng.choice(["1", "12", "0", "-3", "x", " 4", "+5"])
        col = rng.choice(["3", "", None])
        text = rng.choice(["foo bar żółw", "a" * 420 + "foo", "Foo FOO", "żółw\r"])
        rec = p.encode() + b"\0" + line.encode() + b"\0" + (col.encode() + b"\0" if col is not None else b"") + text.encode()
        recs.append(rec)
    out = b"\n".join(recs)
    if rng.random() < 0.5:
        out += b"\n"
    return out


LINKS = ["src/a.cpp", "src/a.cpp:12", "src/a.cpp:12:5", "src/a.cpp:12-20", "src/a.cpp#L12", "src/a.cpp#L12-L20",
         "src/a.cpp#L12C5", "src/a.cpp#l3", "file:///home/ala/a.cpp", "file://localhost/home/ala/a.cpp:3",
         "file:///home/ala/a%20b.cpp#L4", "file://host/x", "https://example.com/a.cpp", "mailto:a@b", "C:/x.cpp:3",
         "a.b:c", "żółw.md:7", "/abs/a.cpp:3:7", "", "a\nb", "src/a%C5%BC.md", "x:0", "x:", "x:12-3", "x#L0",
         "x#Lfoo", "lib.rs:1234567890", "a:1:2:3", "http:12", "v1.2:3", " src/a.cpp ", "x:١٢"]


def lex_rows():
    src = open(os.path.join(REPO, "tests/core/codefiles/tst_codefiles_highlight.cpp"), encoding="utf-8").read()
    rows = []
    for m in re.finditer(r'newRow\("[^"]*"\)\s*<<\s*(QString\(\)|u"((?:[^"\\]|\\.)*)"_s)\s*<<\s*u"((?:[^"\\]|\\.)*)"_s', src):
        lang = "" if m.group(1) == "QString()" else m.group(2)
        code = bytes(m.group(3), "utf-8").decode("unicode_escape").encode("latin-1").decode("utf-8")
        rows.append((lang, code))
    return rows


LANGS = ["c", "cpp", "objectivec", "glsl", "cs", "java", "kotlin", "scala", "groovy", "dart", "swift", "go", "rust",
         "zig", "wgsl", "protobuf", "hcl", "js", "jsx", "ts", "tsx", "qml", "python", "ruby", "php", "perl", "sh",
         "fish", "powershell", "bat", "cmake", "nix", "makefile", "dockerfile", "sql", "haskell", "ocaml", "elixir",
         "erlang", "clojure", "r", "julia", "graphql", "vim", "latex", "css", "scss", "less", "html", "xml", "vue",
         "svelte", "json", "jsonc", "yaml", "ini", "toml", "meson", "markdown", "diff", "gitignore", "lua", "luau",
         "text", "xyz", "", "CPP", "Python"]
CODE = ["int", "x", "=", "\"str\"", "'c'", "`t`", "/*", "*/", "//", "#", "--", ";", "(", ")", "{", "}", "[", "]",
        "<a href='x'>", "</a>", "<!--", "-->", "<![CDATA[", "]]>", "$HOME", "${A}", "$(CC)", "@Deco", "#[attr]",
        "0x1F", "1.5e-3", ".5", "'''", '"""', "r#\"", "\"#", "R\"x(", ")x\"", "''", "''${", "fn", "def", "class",
        "func", "return", "true", "null", "None", "MAX_SIZE", "Widget", "żółw", "😀", "\\begin", "&amp;", "key:",
        "- item", "---", "[section]", "k = v", "```", "~~~", "# Head", "> q", "1. x", "+add", "-del", "@@ -1 +1 @@",
        "!keep", ".cls", "#fff", "!important", "--var", "@media", "%", "&b", "*b", "|", "'it''s'", "\\", "\t", " "]


def code_line():
    return " ".join(rng.choice(CODE) for _ in range(rng.randint(0, 8)))


def corpus():
    items = []
    for _ in range(600):
        p = path() if rng.random() < 0.9 else mutate(path())
        q = rng.choice(QUERIES) if rng.random() < 0.8 else mutate(rng.choice(QUERIES))
        ns = p.rfind("/") + 1
        u16 = len(p[:ns].encode("utf-16-le")) // 2
        items.append(("fuzzy", F.join([q, p, str(rng.choice([u16, u16, 0, 999, -1]))])))
    for _ in range(120):
        files = [path() for _ in range(rng.randint(0, 25))]
        if rng.random() < 0.2:
            files += ["../x", "./a/b", "/abs", "a//b", "a\\b", "c:x", "a\nb"]
        nul = "\0".join(files) + ("\0" if rng.random() < 0.5 else "")
        finds = [rng.choice(files)] if files else []
        finds.append(path())
        items.append(("index", F.join([nul, rng.choice(QUERIES), str(rng.choice([0, 5, 50])), rng.choice("AFD"),
                                       str(rng.choice([200000, 10, 3]))] + finds)))
    for _ in range(150):
        items.append(("clean", rng.choice([path(), mutate(path()), "./a", "a/", "../a", "a/./b", "C:x", "\\a\\b", ""])))
    for _ in range(300):
        items.append(("rg", rg_line()))
    for _ in range(150):
        items.append(("gitgrep", (F.join(opts()) + F + git_grep().hex()).encode()))
    for _ in range(300):
        text = "\n".join(rng.choice(["foo bar", "żółw Żółw ŻÓŁW", "a" * 430 + " foo", "x\r\ny", "Foo\rfoo", "", "😀a😀",
                                     "a.b a+b (x)", "it's", "123 456"]) for _ in range(rng.randint(0, 5)))
        items.append(("search", F.join(opts() + [text])))
    for l in LINKS:
        items.append(("link", l))
        for _ in range(3):
            items.append(("link", mutate(l)))
    for data in [b"", b"a\nb", b"a\r\nb\r\n", b"a\rb", b"\xef\xbb\xbfx\n", b"\xff\xfe", b"x\r", b"\r\n", b"a\nb\r\n",
                 "żółw".encode()]:
        items.append(("shape", data))
    for p in ["a.cpp", "x/Dockerfile", "Dockerfile.dev", "CMakeLists.txt", "a.TSV", "b.csv", "c.CSV", "x.ts.xml",
              "a.tar.gz", "noext", ".gitignore", "a/b.MD", "pic.JPG", "x.svg", "Makefile", "x.rs", "a.h", "flake.lock"]:
        for line in ["a,b;c", "a;b;c,d", "a\tb\tc", "\"a;b\",c", "", "x"]:
            items.append(("path", F.join([p, line])))
    for data in [b"\0", b"abc", b"\x01\x02\x03abc", b"a" * 100 + b"\x01" * 11, b"\x1b[31m", b"\t\n\r\x0c"]:
        items.append(("path", b"x.txt" + F.encode() + data))
    for _ in range(150):
        folder = rng.choice(["/home/ala/p", "/home/ala/p/", "/", "/home/ala/p/../q", ""])
        p = rng.choice(["/home/ala/p/a.cpp", "a.cpp", "./a/../b", "../x", "/home/ala/pq/x", "/home/ala/p", "/home/ala/p/",
                        "/home/ala/p/./x/y", "", "/home/ala/q/z", "x/../../y"])
        items.append(("inside", F.join([folder, p])))
    texts = ["@src/ap", "see @src/a", "(@x", "[@y", "a@b", "@", "@\"a b", "#thr", "x #ab-c", "(#x", "#", "zażółć @żó",
             "@a.b,", "@📁x", "@src/app main", "#[T] #12 ok"]
    for _ in range(400):
        t = rng.choice(texts) if rng.random() < 0.7 else mutate(rng.choice(texts))
        # A caret at a character's edge (a byte offset cannot stand inside a surrogate pair), or out of the text.
        edges = [len(t[:k].encode("utf-16-le")) // 2 for k in range(len(t) + 1)]
        caret = rng.choice(edges + [-1, edges[-1] + 1])
        tok = rng.choice(["src/app/main.cpp", "a b/c.txt", "", " x ", "#[Thread]", "#12"])
        items.append(("mention", F.join([t, str(caret), tok])))
    msgs = ["Look at @src/a.cpp, and @\"a b.txt\" or (@x/y). @z!", "@a @a @b?", "#[Wątek] i #[Inny] #[Wątek]",
            "src/a.cpp:12-14\n```cpp\nint a;\n```\nTo jest komentarz o długości ponad czterdzieści znaków, naprawdę.",
            "x:1\n```\ny\n```", "", "  ", "a@b @", "#[]", "#[" + "a" * 130 + "]", "@\"unclosed"]
    for m in msgs:
        items.append(("message", m))
        for _ in range(3):
            items.append(("message", mutate(m)))
    for _ in range(80):
        folder = rng.choice(["/home/ala/p", "", "/home/ala/p/"])
        paths = [rng.choice(["/home/ala/p/a.cpp", "/home/ala/p/a b.md", "/home/ala/p/x.PNG", "/tmp/y.jpg", "/tmp/z.txt",
                             "/home/ala/p", "/home/ala/p/", "", "/tmp/a`b`.c", "/tmp/a.png", "/home/ala/p/d/e.Svg"])
                 for _ in range(rng.randint(0, 5))]
        items.append(("dropped", F.join([folder] + paths)))
    for _ in range(80):
        items.append(("review", F.join([rng.choice(["src/a.cpp", "x.py", "noext", "a.md"]), str(rng.randint(-1, 20)),
                                        str(rng.randint(-1, 20)), rng.choice(["int a;\n", "```\nx\n```\n\r\n", "", "a``b"]),
                                        rng.choice(["", "  uwaga  ", "żółw"])])))
    for lang, code in lex_rows():
        items.append(("lex", F.join([lang] + code.split("\n"))))
    for lang in LANGS:
        for _ in range(14):
            lines = [code_line() for _ in range(rng.randint(1, 5))]
            if rng.random() < 0.3:
                lines = [mutate(l) for l in lines]
            items.append(("lex", F.join([lang] + lines)))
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

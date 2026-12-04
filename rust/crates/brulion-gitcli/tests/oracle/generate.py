#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt: inputs of the gitcli parsers and what the C++ module made of them.

    python3 -I tests/oracle/generate.py <the built oracle> [<dump folder>]

The oracle is `oracle.cpp` here linked with the C++ module (see its header). Each line of the
fixture: the mode, a tab, the input as hex, a tab, the SHA-256 of the answer (the format
`oracle.cpp` and `tests/qt_oracle.rs` share). With a dump folder the answers are also written
there (`NNNN.txt`) to compare by eye.

The corpus (seeded): the C++ tests' inputs and others like them, each also mutated a few times —
bytes deleted, repeated, cut, replaced, and tokens of the format (NULs, tabs, CRLF, '%', '@', ':',
Polish letters, emoji, invalid UTF-8 for the byte parsers) put in.
"""
import hashlib
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_oracle.txt")
rng = random.Random(20261204)

OID1 = b"61780798228d17af2d34fce4cfbdf35556832472"
OID2 = b"78981922613b2afb6025042ff6bd878ac1994e85"


def z(*tokens):
    return b"".join(t + b"\0" for t in tokens)


def u(text):
    return text.encode()


def ordinary(xy, path, sub=b"N..."):
    return b"1 " + xy + b" " + sub + b" 100644 100644 100644 " + OID1 + b" " + OID2 + b" " + path


# ---- seeds -----------------------------------------------------------------------------------

STATUS = [
    z(b"# branch.oid " + OID1, b"# branch.head main", b"# branch.upstream origin/main", b"# branch.ab +3 -12"),
    z(b"# branch.oid " + OID1, u("# branch.head funkcja/żółw")),
    z(b"# branch.oid (initial)", b"# branch.head main"),
    z(b"# branch.oid " + OID1, b"# branch.head (detached)"),
    z(b"# branch.head main", b"# branch.upstream o/m", b"# branch.ab +-1 --2", b"# stash 2"),
    z(b"# branch.ab + -", b"# branch.ab +1 -", b"# branch.ab +1  -2", b"# stash -1", b"# stash x"),
    z(ordinary(b".M", b"sub/a.txt"), ordinary(b"A.", u("nowy plik.md")), ordinary(b"MM", b"both.txt"),
      ordinary(b"D.", u("usunięty.txt")), ordinary(b".D", b"gone.txt"))
    + b"2 R. N... 100644 100644 100644 " + OID1 + b" " + OID1 + b" R100 d e.txt\0b c.txt\0"
    + b"2 C. N... 100644 100644 100644 " + OID1 + b" " + OID1 + b" C75 kopia.txt\0orig.txt\0"
    + z(u("? zażółć gęślą.txt"), b"? new/deep/file", b"! build/out.o"),
    z(b"u UU N... 100644 100644 100644 100644 " + OID1 + b" " + OID2 + b" " + OID1 + u(" konflikt ł.txt"),
      b"u AA N... 000000 100644 100644 100644 " + OID1 + b" " + OID2 + b" " + OID1 + b" both added",
      ordinary(b".M", b"vendor/lib", b"SC..")),
    z(ordinary(b".M", u("Źdźbło/ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ.md")), b"? line\nbreak.txt", b"? tab\there",
      u("? notatki/🦕.md"), b"? 1 .M N... x"),
    b"2 R. N... 100644 100644 100644 " + OID1 + b" " + OID1 + b" R90 x\0x.old\0"
    + b"2 R. N... 100644 100644 100644 " + OID1 + b" " + OID1 + b" X100 n\0o\0"
    + b"2 R. N... 1o0644 100644 100644 " + OID1 + b" " + OID1 + b" R1 n\0o\0",
    b"\x01\x02\xff\xfe garbage \0 more\0\0\0",
    b"1 .M N... 100644\n? x\n",
    z(b"x whatever", b"? fine.txt", b"? ", b"?", b"! x", b"1 .M N... +100644 100644 100644 abcd abcd p"),
    z(b"1 .M N... 1006440 100644 100644 abcd abcd p", b"1 .M N... 77777777777 1 1 abcd abcd p",
      b"1 .M N...  100644 100644 abcd abcd p", b"1 .M N... 100644 100644 100644 abc abcd p"),
    z(b"2 R. N... 100644 100644 100644 abcd abcd R100 new name"),
    b"\xef\xbb\xbf? bom.txt\0? \xef\xbb\xbfbom2\0? \xc5\0? \xe2\x82\0? \xf0\x9f\x98\0? \xed\xa0\x80\0? \xc0\xaf\0",
]

DIFF = [
    z(b"1\t0\tsub/a.txt", u("12\t3\tzażółć gęślą.txt"), b"-\t-\tobraz.png", b"0\t0\t", b"b c.txt", b"d e.txt"),
    z(b"2\t2\ta\tb\nc", b"garbage", b"1\tx", b"one\ttwo\tpath", b"-1\t2\tpath", b"-\t2\tpath", b"+1\t 2\tp"),
    b"3\t4\tlast",
    z(b":100644 100644 abaddc0b9edd523c69166a2c9f3a9e31a4c873e3 658dd9d519864a95c710a75d0febf5de2289663a M",
      b"mod.txt",
      b":000000 100644 0000000000000000000000000000000000000000 8ba3a16384aacc37d01564b28401755ce8053f51 A",
      u("new/deep/nowy plik ś.txt"),
      b":100644 100644 " + OID1 + b" " + OID1 + b" R100", b"b c.txt", b"d e.txt",
      b":160000 160000 " + OID1 + b" " + OID2 + b" M", b"vendor/lib",
      b":100644 120000 " + OID1 + b" " + OID2 + b" T", b"link"),
    z(b":100644 100644 abcd abcd M", b"p", b":junk", b"1\t1\tp", b":100644 100644 abcd abcd C9999", b"a", b"b",
      b":100644 100644 abcd abcd Q", b"p", b":100644 abcd", b":", b":::", b"::: :"),
    z(b":100644 100644 abcd abcd R100", b"only old"),
    z(b":100644 100644 abcd abcd M extra fields", b"x", b":0 0 abcd abcd D", b""),
]

WORKTREES = [
    z(b"worktree /home/ja/projekt", b"HEAD e7d0f3081712448569561c1efb757927caf94140", b"branch refs/heads/main", b"",
      u("worktree /home/ja/wt/gałąź z\nnową linią"), b"HEAD " + OID1, u("branch refs/heads/funkcja/ćma"),
      b"locked na dysku USB", b"", u("worktree /tmp/odłączony"), b"HEAD " + OID2, b"detached",
      b"prunable gitdir file points to non-existent location", b"", u("worktree /srv/goły.git"), b"bare", b""),
    b"worktree /home/ja/projekt\r\nHEAD e7d0f30817\r\nbranch refs/heads/main\r\n\r\n"
    b"worktree /home/ja/inny\nHEAD 61780798\nlocked\n",
    u("worktree D:/repo z spacją\r\nHEAD 61780798\r\ndetached\r\nlocked w użyciu\r\n\r\n"),
    z(b"HEAD abc", b"branch refs/heads/x", b"", b"worktree ", b"HEAD abc", b"worktree /a", b"unknown thing", b"HEAD"),
    b"\xff\xfe\x00worktree /b\x00branch refs/heads/\x00branch heads/x\x00locked\x00prunable\x00",
]


def branch_records(*records):
    return b"".join(z(*fields) + b"\n" for fields in records)


BRANCHES = [
    branch_records(
        (b"refs/heads/main", OID1, b"origin/main", b"ahead 2, behind 5", b"*", b"/home/ja/projekt", b""),
        (u("refs/heads/funkcja/żółw"), OID2, b"", b"", b" ", u("/home/ja/wt/żółw"), b""),
        (b"refs/heads/stara", OID2, b"origin/stara", b"gone", b" ", b"", b""),
        (b"refs/heads/tylko-przed", OID2, b"origin/x", b"ahead 7", b" ", b"", b""),
        (b"(HEAD detached at 6178079)", OID1, b"", b"", b" ", b"", b""),
        (b"refs/remotes/origin/HEAD", OID1, b"", b"", b" ", b"", b"refs/remotes/origin/main"),
        (b"refs/remotes/origin/main", OID1, b"", b"", b" ", b"", b""),
        (b"refs/remotes/origin/stara", OID1, b"", b"", b" ", b"", b""),
        (b"refs/tags/v1", OID1, b"", b"", b" ", b"", b""),
    ),
    branch_records(
        (b"refs/heads/master", OID1, b"", b" ahead 1 ,, behind  2 ", b"*", b"", b""),
        (b"refs/heads/trunk", OID1, b"", b"ahead x, behind", b" ", b"", b""),
        (b"refs/heads/", OID1, b"", b"", b" ", b"", b""),
    ),
    b"main\nfeature\n",
    z(b"refs/heads/cut", b"abc"),
    b"\xff\x00\x00\x00\x00\x00\x00\x00",
]

LOG = [
    z(b"1" * 40, b"2" * 40, u("Zofia Żółć"), b"zofia@example.com", b"1700000000", u("Poprawka: łączenie gałęzi"),
      b"\n" + b"2" * 40, b"", b"Jan", b"jan@example.com", b"1600000000", b"Root",
      b"\n" + b"3" * 40, b"1" * 40 + b" " + b"2" * 40, b"Ann", b"ann@example.com", b"1800000000", b"Merge branch 'x'")
    + b"\n",
    z(b"zzzz", b"", b"a", b"b", b"1", b"s", b"\n" + b"4" * 40, b"", b"a"),
    z(b"5" * 40, b"", b"a", b"b", b"x", b"s", b"\r\n" + b"6" * 7, b"abc 1234567 " + b"A" * 40, b"", b"", b" -12 ", b""),
    b"garbage without nuls",
]

STASHES = [
    z(b"stash@{0}", b"a" * 40, b"1700000000", u("On main: przed zmianą"), b"\nstash@{1}", b"b" * 40, b"1600000000",
      u("WIP on funkcja/żółw: 1a2b3c4 Coś"), b"\nstash@{x}", b"c" * 40, b"1", b"broken", b"\nstash@{2}", b"d" * 40,
      b"5", b"autostash") + b"\n",
    z(b"stash@{}", b"a" * 40, b"1", b"On : x", b"stash@{-1}", b"a" * 40, b"1", b"On x:y", b"stash@{ 3 }", b"a" * 7,
      b"", b"WIP on : x"),
]

REMOTES = [
    b"origin\tgit@github.com:ja/repo.git (fetch)\norigin\tgit@github.com:ja/repo.git (push)\n"
    b"upstream\thttps://github.com/org/repo.git (fetch)\nupstream\tno-push (push)\r\n"
    + u("local\t/home/ja/kopia zapasowa (fetch)\nbroken line\n\tno name (fetch)\n"),
    b"origin\tgit@ghe.example.com:ja/repo.git (fetch)\nupstream\thttps://ghe.example.com/org/repo (fetch)\n",
    b"origin\tgit@github.com:ja/repo.git (fetch)\nupstream\thttps://github.com/JA/repo (fetch)\n",
    b"origin\tgit@github.com:ja/repo.git (fetch)\nupstream\thttps://gitlab.com/org/repo (fetch)\n"
    b"fork\tssh://git@github.com:22/ja/repo.git (push)\nfork\t/local (fetch)\n",
    b"origin\thttps://x:tok@GitHub.com/ja/repo (push)\norigin\t/local/path (fetch)\nupstream\tgit@github.com:org/r.git (fetch)\n",
]

PRVIEW = [
    u('{"number":17,"url":"https://github.com/ja/repo/pull/17","state":"OPEN","isDraft":false,"title":"Żółw",'
      '"baseRefName":"main"}'),
    b'{"number":3,"url":"https://github.com/a/b/pull/3","state":"OPEN","isDraft":true}',
    b'{"number":4,"url":"https://github.com/a/b/pull/4","state":"MERGED","isDraft":true}',
    b'{"number":5,"url":"https://github.com/a/b/pull/5","state":"CLOSED"}',
    b'{"number":5,"state":"OPEN"}',
    b'{"number":5,"url":"javascript:alert(1)","state":"OPEN"}',
    b"no pull requests found",
    b"[1,2]",
    b'{"number":5.5,"url":"http://x/pull/5","state":"merged","isDraft":"true"}',
    b'{"number":1e3,"url":"http://x/pull/5","state":"Closed","title":7}',
    b'{"number":-2,"url":"http://x"}',
    b'{"number":2147483648,"url":"http://x"}',
    b'\xef\xbb\xbf{"number":9,"url":"https://h/pull/9","title":"\xef\xbb\xbfBOM"}',
]

REPOLIST = [
    u('[{"nameWithOwner":"janusz-bit/brulion","description":"Notatki  w\\nMarkdown","url":"https://github.com/janusz-bit/brulion",'
      '"sshUrl":"git@github.com:janusz-bit/brulion.git","isPrivate":false,"isFork":false,"isArchived":false,'
      '"updatedAt":"2026-11-26T12:00:00Z"},{"nameWithOwner":"janusz-bit/prywatne","description":"","isPrivate":true,'
      '"isFork":true,"isArchived":true},{"nameWithOwner":"bez-nazwy"},{"nameWithOwner":"../../etc/passwd"},'
      '{"description":"no name"},7]'),
    b'[{"nameWithOwner":"a/b\\n"},{"nameWithOwner":"a/b\\n\\n"},{"nameWithOwner":"a_/b"},{"nameWithOwner":"a/b.c-d_e"}]',
    u('[{"nameWithOwner":"o/r","description":"' + "długi opis 😀 " * 30 + '"}]'),
    b"{}",
    b"[",
    b"",
]

PATCH = u(
    "diff --git a/plik ż.txt b/plik ż.txt\nindex 1111111..2222222 100644\n--- a/plik ż.txt\n+++ b/plik ż.txt\n"
    "@@ -1,6 +1,6 @@ sekcja\n 1\n 2\n-3\n+trzy\n 4\n 5\n 6\n"
    "@@ -7,5 +7,6 @@\n 7\n 8\n 9\n+9½\n 10\n 11\n"
    "@@ -12,7 +13,6 @@\n 12\n 13\n 14\n-15\n 16\n 17\n 18\n")
PATCHES = [
    PATCH,
    b"diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,4 +1,4 @@\n a\n-b\n+B\n-c\n+C\n d\n@@ -10,2 +10,3 @@\n j\n"
    + u("+żółw\n") + b" k\n",
    b"diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,4 +1,4 @@\n a\n-b\n-c\n+B\n+C\n d\n",
    b"diff --git a/y b/y\n--- a/y\n+++ b/y\n@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+B\n"
    b"\\ No newline at end of file\n",
    b"diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n jeden\r\n-dwa\r\n\\ No newline at end of file\n"
    b"+dwa!\r\n\\ No newline at end of file\n",
    b"diff --git a/n b/n\nnew file mode 100644\n--- /dev/null\n+++ b/n\n@@ -0,0 +1,2 @@\n+a\n+b\n",
    b"diff --git a/d b/d\ndeleted file mode 100644\n--- a/d\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-a\n-b\n",
    b"garbage\n@@ nonsense @@\n+x\n",
    b"diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,3 +1,3 @@\n a\n-b\n@@ -10,1 +10,1 @@\n-x\n+y\n",
    b"diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\ndiff --git a/y b/y\n--- a/y\n+++ b/y\n@@ -1 +1 @@\n-c\n+d\n",
    b"diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,3 +1,3 @@\n a\n\n-c\n+d\n",
    b"diff --git a/obraz.png b/obraz.png\nindex 1..2 100644\nBinary files a/obraz.png and b/obraz.png differ\n",
    b"diff --git a/x b/x\n@@ -3,3 +3,4 @@  two spaces\n a\n+b\n+c\n-d\n e\n@@ -20 +21,0 @@\n-z\n"
    b"@@ -30,2 +30,2 @@\n-p\n+P\n-q\n+Q\n@@ -40,0 +40,1 @@\n+n\n",
    b"diff --git a/x b/x\n@@ -1,2 +1,2 @@\n-a\n\\ x\n+b\n\\ y\n c\n\\ z\n",
    b"@@ -+1,1 +1,1 @@\n-a\n+b\n@@ - 1,1 +1,1 @@\n-a\n+b\n@@ -1,-1 +1 @@\n@@ -2147483647,1 +2147483647,1 @@\n-a\n+b\n",
]

CONFLICT = [
    u("a\n<<<<<<< HEAD\nb\n=======\nc\n>>>>>>> gałąź\n"), b"x\n>>>>>>> theirs", b"<<<<<<<\n",
    b"a\r\n<<<<<<<\r\nb\r\n", b"<<<<<<< ours\n", b"  <<<<<<< HEAD\n", b"<<<<<<<< eight\n", b"a <<<<<<< b\n",
    b"=======\n", b"", b"<<<<<<<\r", b"<<<<<<<\t x", b">>>>>>>\r\r\n",
]

CLONE = [
    "janusz-bit/brulion", "  Org/My.Repo.git ", "github.com/ja/notatki", "https://github.com/ja/repo",
    "https://github.com/ja/repo.git", "https://www.github.com/ja/repo", "https://github.com/ja/repo/tree/main/src/core",
    "https://github.com/ja/repo/pull/12/files?diff=split#x", "https://github.com/ja/repo?tab=readme",
    "https://gitlab.com/grupa/podgrupa/projekt", "https://gitlab.com/grupa/projekt/-/tree/main",
    "https://codeberg.org/ja/repo/src/branch/main/README.md", "https://ja:ghp_x@github.com/ja/repo.git",
    "https://git.example.com:8443/zespół/repo.git", "git@github.com:ja/repo.git", "example.org:team/tool",
    "ssh://git@github.com/ja/repo.git", "ssh://git@host.example:2222/a/b.git", "https://gitlab.com/ja/żółć",
    "https://gitlab.com/ja/%C5%BC%C3%B3%C5%82%C4%87", "--upload-pack=touch /tmp/x", "  -u x",
    "ext::sh -c touch% /tmp/pwned", "fd::17", "github.com::ja/repo", "ftp://example.com/a/b", "janusz-bit",
    "janusz-bit/", "https://github.com/janusz-bit", "https://github.com", "https://example.com/a/../b",
    "git@example.com:../../etc", "https://example.com/a b/c", "https://github.com/ja/repo\n--upload-pack=x",
    "../repo", "zażółć gęślą jaźń", "https://example.com:x/a/b", "https://exa_mple!/a/b",
    "/srv/git//kopia/../repo.git/", "file:///tmp/a%20b/../c.git?x#y", ":zasób", "file://Host:22/x/y", "file:rel",
    "file:///tmp/%E2%82x/%zz", "/..", "//serwer/x", "FILE:/x/y", "file://", "file://u:p@H/x", "file://[::1]/x",
    "file:///%3Fq", "HTTPS://GitHub.COM/Ja/Repo.GIT", "httpſ://github.com/a/b", "Https://h.pl:65536/a/b",
    "https://[::1]:8080/a/b", "https://[::1]/a/b.git", "git://h.pl/a/b", "ssh://h.pl/a", "ssh://u@[fe80::1]:22/a/b",
    "user@[::1]:a/b.git", "a:b@host:x/y", "a:b@c::d", "ab:x@c::d", "u@h:/abs/path", "h:", "@h:a/b", "h@:a/b",
    "x/y.git.git", "x/.git", "x/..", "x/con.git", "https://h.pl/a/CON", "https://h.pl/a/nul.txt",
    "https://h.pl/a/lpt1 ", "https://h.pl/a/b%2Fc", "https://h.pl/a/%zz", "https://h.pl/a/%C5", "https://h.pl/a/b.",
    "https://h.pl/a/b.GiT", "https://github.com/a/b/c/d.git", "https://gitlab.com/a/b/-/c", "https://h.pl/a/tree",
    "https://h.pl/a/b/tree/x", "https://h.pl//a//b//", "https://h.pl/a/b#frag?x", "ssh://h.pl/a/b#x?y",
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/x", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/x", "-a/b", "a-/b", "a/b c",
    "Ќ/x", "ż/x", "h.pl/a/b", "h.p/a/b", "localhost:a/b", "C:\\repos\\x", "C:/repos/x", "\\\\srv\\share",
    "https://h.pl/a/b?x=1#y", "http://u@h.pl/" + "s" * 300 + "/r", "https://h.pl/a/" + "n" * 260,
]

PROGRESS = [
    "", "Cloning into 'repo'...\n", "Cloning into 'repo'...\nremote: Enumerating objects: 1234, done.\n",
    "remote: Counting objects:  45% (5/11)\r",
    "remote: Total 1000\nReceiving objects:  12% (120/1000)\rReceiving objects:  45% (450/1000), 12.40 MiB | 3.10 MiB/s\r",
    "Receiving objects: 100% (1000/1000), 30.00 MiB | 4.00 MiB/s, done.\n",
    "Receiving objects: 100% (10/10), done.\nResolving deltas:  30% (3/10)\r", "Resolving deltas: 100% (10/10), done.\n",
    "Resolving deltas: 100% (10/10), done.\nUpdating files:  71% (500/700)\r", "Receiving objects:  4",
    "\r\r\n%%%: 999%\n", "Checking out files: 999% (1/1), done.", "Compressing objects:\n 50%",
    "Receiving objects:\t\x0b\x0c 7% (1/2), " + "ż" * 100, "Receiving objects: 5% (1/2),  done.  ",
    "remote: remote: Counting objects: 1%", "Updating files: 0005%", "Receiving objects: 50% (1/2), a), b",
]

AUTH = [
    "git@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository.",
    "Host key verification failed.", "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
    "remote: Invalid username or password.\nfatal: Authentication failed for 'x'",
    "fatal: unable to access 'https://x/': The requested URL returned error: 403",
    "remote: Repository not found.", "Could not resolve host: nie.example", "", "AUTHENTICATION FAILED",
    "PERMİSSİON DENIED (PUBLICKEY)", "returned error: 401", "returned error:  401",
]

REMOTE_URL = [
    "git@github.com:ja/repo.git", "https://github.com/Org/My.Repo", "https://github.com/org/repo.git/",
    "https://x:ghp_secret@GitHub.com/org/repo", "ssh://git@example.org:2222/grupa/podgrupa/repo.git",
    "git://github.com/a/b", "/home/ja/repo", "../repo", "C:\\repos\\x", "https://github.com/repo", "",
    "  git@h:a/b  ", "ż:a/b", "żż:a/b", "h:a//b/c", "h:a/b c", "https:///a/b", "://h/a/b", "h://a/b/c/.git",
    "https://h/a/b/", "u@h:/a/b.GIT", "https://h/a b/c", "h:a/b.git.git", "HOST:x/y",
]

RULES = [
    "main", "funkcja/nowa-rzecz", "poprawka/zażółć-gęślą", "origin/main", "v1.2.3", "", "-f", "moja gałąź", "a..b",
    "a@{1}", "@", "HEAD", "a~1", "a^", "a:b", "a?", "a*", "a[b", "a\\b", "a\tb", "a\nb", "a/", "/a", "a//b", "a.",
    "a/.b", "a/b.lock", "0123456789abcdef", "thread-7/turn_12", "żółw", "a" * 200, "a" * 201, "a" * 250, "a" * 251,
    "ż" * 125, "ż" * 126, "😀" * 62, "😀" * 63, "a.txt", "new/deep/nowy plik ś.txt", ".gitignore", "a/..b/c",
    "line\nbreak", "/etc/passwd", "../outside", "a/../../b", "./a", ".git/config", "sub/.GIT/hooks/x", "C:/Windows",
    "c:plik", "//serwer/udział/plik", ".git./config", "a/.GIT /hooks/x", "GIT~1/config", "git~2/plik", "wersja 1.2./plik",
    "a\0b", "ż:x", "😀:x", ".gİt/x", ".ǧit/x", "notatki", "ja/my-repo.v2_x", ".", "ja/..", "--public", "my repo",
    "notatki-żółw", "a/b/c", "Tytuł\n\nTreść", "\n  \n  Właściwy tytuł  \nreszta", "Tytuł\r\nTreść", " \n\t\n",
    "\u00a0\u2003tytuł\u3000\n", "\u0085x", "x\x7f", "refs/brulion/checkpoints/abc", "HEAD:secret", "--output=/tmp/x",
]

PRURL = [
    "https://github.com/ja/projekt/pull/42\n",
    "\nCreating pull request for funkcja into main in ja/projekt\n\nhttps://github.com/ja/projekt/pull/7\n",
    "a pull request for branch \"x\" into branch \"main\" already exists:\nhttps://github.com/o/r/pull/5",
    "https://git.firma.pl/zespół/repo/pull/1234", "https://github.com/a/b/pull/1 then https://github.com/a/b/pull/2",
    "https://github.com/a/b/issues/3", "Creating pull request\r\n\r\nhttps://github.com/ja/projekt/pull/8\r\n",
    "GraphQL: Head sha can't be blank", "", "https://h/a\u00a0b/pull/3", "http://h/pull/1/pull/2x", "<https://h/pull/9>",
    "https://h/pull/", "HTTPS://h/pull/1", "https://h/x/pull/12'", "https://h\x0b/pull/3",
]

BYTE_TOKENS = [b"\0", b" ", b"\t", b"\n", b"\r\n", b":", b"/", b"%", b"@", b"#", b"?", b".", b"-", b"+", b"\\", b'"',
               b"0", b"9", b"-1", b"100644", b"R100", OID1, u("ż"), u("😀"), b"\xff", b"\xc5", b"\xe2\x82", b"\xef\xbb\xbf",
               b"refs/heads/", b"refs/remotes/", b"# branch.", b"? ", b"1 .M N... ", b"@@ -1,2 +1,2 @@\n", b"\n-x\n",
               b"\n+y\n", b"\n z\n", b"\\ No newline at end of file\n", b"diff --git ", b"worktree ", b"stash@{",
               b"\"", b"{", b"}", b"[", b"]", b",", b"true", b"null", b"\"number\":", b"\"url\":\"http://h/p\""]
STRING_TOKENS = [" ", "\t", "\n", "\r", ":", "/", "//", "%", "%2F", "%C5%BC", "@", "#", "?", ".", "..", "-", "_", "~",
                 "\\", "ż", "Ż", "😀", "\u00a0", "ſ", "K", "İ", "https://", "ssh://", "git@", "file:", ".git", ":22",
                 "github.com", "tree", "pull", "-", "[", "]", "::", "%zz", "Receiving objects: ", "45% ", "(1/2), ",
                 ", done.", "\r", "remote: ", "/pull/", "123"]


def mutate(seed, tokens, as_text):
    s = bytearray(seed)
    for _ in range(rng.randint(1, 4)):
        op = rng.randrange(6)
        if op == 0 and s:
            at = rng.randrange(len(s))
            del s[at:at + rng.randint(1, 8)]
        elif op == 1:
            at = rng.randint(0, len(s))
            token = rng.choice(tokens)
            s[at:at] = token.encode() if isinstance(token, str) else token
        elif op == 2 and s:
            at = rng.randrange(len(s))
            token = rng.choice(tokens)
            s[at:at + 1] = token.encode() if isinstance(token, str) else token
        elif op == 3 and s:
            del s[rng.randrange(len(s)):]
        elif op == 4 and s:
            a = rng.randrange(len(s))
            b = min(len(s), a + rng.randint(1, 40))
            s[b:b] = s[a:b]
        else:
            s.insert(rng.randint(0, len(s)), rng.randrange(256))
    out = bytes(s)
    if as_text:
        out = out.decode("utf-8", "replace").encode()
    return out


def corpus():
    groups = [
        ("status", STATUS, BYTE_TOKENS, False, 25),
        ("diff", DIFF, BYTE_TOKENS, False, 30),
        ("worktrees", WORKTREES, BYTE_TOKENS, False, 30),
        ("branches", BRANCHES, BYTE_TOKENS, False, 30),
        ("log", LOG, BYTE_TOKENS, False, 30),
        ("stashes", STASHES, BYTE_TOKENS, False, 40),
        ("remotes", REMOTES, BYTE_TOKENS, False, 30),
        ("prview", PRVIEW, BYTE_TOKENS, False, 10),
        ("repolist", REPOLIST, BYTE_TOKENS, False, 20),
        ("patch", PATCHES, BYTE_TOKENS, False, 25),
        ("conflict", CONFLICT, BYTE_TOKENS, False, 6),
        ("clone", [u(t) for t in CLONE], STRING_TOKENS, True, 6),
        ("proto", [u(t) for t in CLONE], STRING_TOKENS, True, 3),
        ("cred", [u(t) for t in CLONE], STRING_TOKENS, True, 2),
        ("progress", [u(t) for t in PROGRESS], STRING_TOKENS, True, 20),
        ("auth", [u(t) for t in AUTH], STRING_TOKENS, True, 5),
        ("remoteurl", [u(t) for t in REMOTE_URL + CLONE], STRING_TOKENS, True, 4),
        ("rules", [u(t) for t in RULES], STRING_TOKENS, True, 5),
        ("prurl", [u(t) for t in PRURL], STRING_TOKENS, True, 12),
    ]
    out = []
    for mode, seeds, tokens, as_text, per_seed in groups:
        for seed in seeds:
            out.append((mode, seed))
            for _ in range(per_seed):
                out.append((mode, mutate(seed, tokens, as_text)))
    # (The same input twice would only be compared twice.)
    seen = set()
    unique = []
    for item in out:
        if item not in seen:
            seen.add(item)
            unique.append(item)
    return unique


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

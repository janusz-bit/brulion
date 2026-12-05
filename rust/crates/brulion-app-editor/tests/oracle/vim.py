#!/usr/bin/env python3
"""Generates Vim key scripts for the differential test of Vim over the page and records the C++
answers.

    python3 -I vim.py <vim-oracle binary> <count> <out.txt.gz> [seed]

Each script is a page (Polish text, emoji, combining marks, nested lists, tasks, headings, code
fences, quotes, tables, frontmatter), a block to start editing in at a UTF-16 position, and 1–25
tokens of Vim keys (motions, operators, text objects, visual modes, counts, registers, macros, Ex
commands, insert-mode typing); half of them keep the registers the scripts before them left, a
third run in source mode (the page's text in the source TextEdit). Run it inside `nix develop`
(the oracle's TextEdit needs QtQuick's QML). The oracle (tests/oracle/vim.cpp) runs them through the real
VimSession + PageController + FakeEditorHost (TZ=UTC, offscreen); every output line is
"<script hex>\t<answer hex>" — tests/vim_oracle.rs replays the scripts and compares each token's
dump (the page's text, the caret, the mode, the message, the selected rows) and the text after `u`
back to the start.
"""

import gzip
import os
import random
import subprocess
import sys
import tempfile

WORDS = [
    "Zażółć", "gęślą", "jaźń", "źdźbło", "Łódź", "pięć", "ćma", "żółw", "kot", "dom", "ala", "ma",
    "naïve", "áb", "😀", "👍🏽", "🇵🇱", "👨‍👩‍👧", "日本", "x", "ab", "1", "42", "2026-11-23",
    "**gruby**", "`kod`", "[[Inna]]", "#tag", "zdanie.", "Koniec.", "(nawias)", "\"cytat\"",
]

LINES = [
    "- {}", "- {} {}", "\t- {}", "\t\t- {} {}", "- [ ] {}", "- [x] {}", "\t- [ ] {} {}", "* {}",
    "1. {}", "{}", "{} {} {}", "# {}", "## {} {}", "> {}", "> {}\n> {}", "- {}\n  {}",
    "```js\n{}\n  {}\n```", "| a | b |\n| --- | --- |\n| {} | {} |", "", "",
]

TOKENS = [
    "h", "j", "k", "l", "w", "W", "b", "B", "e", "ge", "0", "^", "$", "gg", "G", "x", "X", "dd",
    "yy", "p", "P", "J", "gJ", "~", "u", "<C-r>", ".", "dw", "de", "cw", "cc", "S", "s", "D", "C",
    "o", "O", "A", "I", "i", "a", ">>", "<<", ">j", "<k", "rą", "r😀", "R", "vjd", "vey", "Vjd",
    "Vy", "V>", "<C-v>jld", "<C-v>jIż<Esc>", "<C-v>j$Aę<Esc>", "viwy", "ciw", "diw", "daw", "das",
    "dis", "ci(", "da\"", "yiw", ":s/a/ż/g<CR>", ":%s/ó/o/<CR>", ":g/ż/d<CR>", ":v/a/normal A!<CR>",
    "<C-a>", "5<C-x>", "3x", "2j", "3k", "zc", "zo", "za", "yyp", "ddp", "fż", "Fa", "t ", "T ",
    ";", ",", "<Esc>", "<CR>", "<BS>", "żółw", "😀", " ", "ab", "ą", "\"ayy", "\"ap", "\"Ayy",
    "qqxjq", "@q", "*", "#", "n", "N", "/ż<CR>", "?a<CR>", "%", ")", "(", "}", "{", "dap", "gUiw",
    "guu", "g~w", "Rźń<Esc>", "mx", "'x", "`x", "d'x", "<C-o>", "<C-i>", "H", "L", "M", "zt",
    "2dd", "d2w", "c$nowe<Esc>", "yyP", "xp", "ddkP", "J.", "A<CR>dalej<Esc>", "O<Esc>",
    "o<CR><Esc>", "ix<BS><BS><Esc>",
]


def word(rng):
    return rng.choice(WORDS)


def page(rng):
    parts = []
    if rng.random() < 0.15:
        parts.append("---\ntytuł: Próba\n---")
    for _ in range(rng.randint(0, 7)):
        line = rng.choice(LINES)
        parts.append(line.format(*[word(rng) for _ in range(line.count("{}"))]))
    text = "\n".join(parts)
    if text and rng.random() < 0.9:
        text += "\n"
    return text


def utf16_len(s):
    return len(s.encode("utf-16-le")) // 2


def char_start(text, units):
    """The UTF-16 position of the character `units` is in (never inside a surrogate pair)."""
    seen = 0
    for c in text:
        n = 2 if ord(c) > 0xFFFF else 1
        if seen + n > units:
            return seen
        seen += n
    return seen


def script(rng, first):
    content = page(rng)
    row = rng.randint(-1, 6)
    cursor = rng.randint(0, 12)
    keys = [rng.choice(TOKENS) for _ in range(rng.randint(1, 25))]
    # Half of the scripts keep the registers the scripts before them left (yank here, put there).
    fresh = "1" if first or rng.random() < 0.5 else "0"
    # A third in source mode: the content is the source TextEdit's text, the cursor its position.
    mode = "s" if rng.random() < 0.3 else "b"
    if mode == "s":
        cursor = char_start(content, rng.randint(0, utf16_len(content)))
    return "\x1f".join([content, str(row), str(cursor), "\x1d".join(keys), fresh, mode])


def main():
    binary, count, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    seed = int(sys.argv[4]) if len(sys.argv) > 4 else 20261204
    rng = random.Random(seed)
    scripts = [script(rng, i == 0) for i in range(count)]
    with tempfile.TemporaryDirectory(prefix="vo") as d:
        env = dict(os.environ, TZ="UTC", QT_QPA_PLATFORM="offscreen", HOME=d,
                   XDG_CONFIG_HOME=d + "/c", XDG_DATA_HOME=d + "/d", XDG_RUNTIME_DIR=d + "/r")
        for sub in ("c", "d", "r"):
            os.makedirs(d + "/" + sub)
        inp = "".join(s.encode().hex() + "\n" for s in scripts)
        res = subprocess.run([binary], input=inp.encode(), capture_output=True, env=env, check=True)
    answers = res.stdout.decode().split()
    assert len(answers) == len(scripts), (len(answers), len(scripts))
    with gzip.open(out, "wt", encoding="ascii") as f:
        for s, a in zip(scripts, answers):
            f.write(s.encode().hex() + "\t" + a + "\n")


if __name__ == "__main__":
    main()

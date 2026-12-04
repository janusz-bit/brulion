#!/usr/bin/env python3
"""Writes tests/common/mod.rs from the C++ tests' fixtures.h (run from the repository's root):

    python3 -I rust/crates/brulion-canvas/tests/oracle/fixtures_to_rust.py
"""
import re

src = open('tests/core/canvas/fixtures.h', encoding='utf-8').read()
names = {'obsidian': 'obsidian', 'specSample': 'spec_sample', 'pretty': 'pretty', 'advanced': 'advanced',
         'escaped': 'escaped', 'escapedShort': 'escaped_short', 'escapedWritten': 'escaped_written'}
out = ["//! Canvas files as their writers make them (`tests/core/canvas/fixtures.h`, written by\n"
       "//! `oracle/fixtures_to_rust.py`): Obsidian, the spec's sample, a pretty-printed file, Obsidian\n"
       "//! with the Advanced Canvas plugin, a BOM with CRLF, escapes.\n#![allow(dead_code)]\n"]
for m in re.finditer(r'inline QString (\w+)\(\)\s*\{\s*return uR"js\((.*?)\)js"_s;', src, re.S):
    out.append(f'pub fn {names[m.group(1)]}() -> &\'static str {{\n    r##"{m.group(2)}"##\n}}\n')
out.append('pub fn crlf_bom() -> &\'static str {\n    "\\u{FEFF}{\\r\\n  \\"nodes\\": [\\r\\n    {\\"id\\": \\"a\\", '
           '\\"type\\": \\"text\\", \\"text\\": \\"ą\\", \\"x\\": 1, \\"y\\": 2, \\"width\\": 250, \\"height\\": 60}'
           '\\r\\n  ],\\r\\n  \\"edges\\": []\\r\\n}\\r\\n"\n}\n')
open('rust/crates/brulion-canvas/tests/common/mod.rs', 'w', encoding='utf-8').write('\n'.join(out))

#!/usr/bin/env python3
"""The AT-SPI tree of every application on the accessibility bus (docs/GPUI-EVALUATION.md
"Accessibility"): role, name and the first characters of text, indented, at most DEPTH levels and
LIMIT nodes; then the count of nodes by role.

  atspi-dump.py [DEPTH] [LIMIT]
"""
import sys
from collections import Counter

import pyatspi

depth_max = int(sys.argv[1]) if len(sys.argv) > 1 else 12
limit = int(sys.argv[2]) if len(sys.argv) > 2 else 60
roles = Counter()
printed = 0


def text_of(node):
    try:
        t = node.queryText()
        return t.getText(0, min(t.characterCount, 60))
    except Exception:
        return None


def walk(node, depth):
    global printed
    if node is None or depth > depth_max:
        return
    role = node.getRoleName()
    roles[role] += 1
    if printed < limit:
        text = text_of(node)
        print("  " * depth + f"{role}: {node.name!r}" + (f" text={text!r}" if text else ""))
        printed += 1
    for i in range(node.childCount):
        walk(node.getChildAtIndex(i), depth + 1)


desktop = pyatspi.Registry.getDesktop(0)
for app in desktop:
    if app is None:
        continue
    print(f"== application {app.name!r}")
    walk(app, 0)
print("nodes by role:", dict(roles.most_common()))

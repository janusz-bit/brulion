#!/usr/bin/env python3
"""R8's keep rules of Brulion's APK without Qt Quick (src/app/entry/android/apk; docs/ATRAMENT.md's
M5 Android row): the Java classes its native libraries reach through JNI, read from the libraries
themselves — never written by hand, so a class a new Qt looks up is kept as soon as it is packed.

  atrament-android-keep.py rules <lib.so>...        the rules (stdout)
  atrament-android-keep.py check <rules> <lib.so>... 1 when a library names a class the rules do not keep

A library names a Java class for FindClass, GetMethodID's signatures and RegisterNatives as
"org/qtproject/qt/android/QtNative" (or "Lorg/…;" inside a signature, or dotted for Class.forName):
each one found is kept whole, with its members — JNI finds members by name. The app's own Java
(io.github.januszbit.**: the view, its input connection, pickers, sharing, media) is kept whole too:
its natives and the methods its native side calls by name.
"""
import re
import sys

# The packages whose classes native code reaches: Qt's Java, and ours.
PACKAGES = ("org/qtproject/", "io/github/januszbit/")
NAME = re.compile(rb"(?:org|io)[/.](?:qtproject|github)[/.][A-Za-z0-9_$/.]+")
OWN = "io.github.januszbit.**"
FIXED = """\
# Brulion's APK without Qt Quick: R8's keep rules, written by scripts/atrament-android-keep.py from
# the classes its native libraries name (JNI) — do not edit.
-keep class io.github.januszbit.** { *; }
-keepclasseswithmembernames,includedescriptorclasses class * { native <methods>; }
-keepattributes SourceFile,LineNumberTable
-dontwarn org.qtproject.**
"""


def classes(paths):
    """The Java classes (dotted, inner classes with $) the libraries name."""
    found = set()
    for path in paths:
        data = open(path, "rb").read()
        for match in NAME.finditer(data):
            name = match.group().decode("ascii").replace(".", "/").rstrip("/")
            if not name.startswith(PACKAGES):
                continue
            # (A package's prefix alone, "org/qtproject/qt/android/", names no class.)
            last = name.rsplit("/", 1)[-1]
            if last and (last[0].isupper() or "$" in last):
                found.add(name.replace("/", "."))
    return found


def rules(paths):
    return FIXED + "".join("-keep class %s { *; }\n" % c for c in sorted(classes(paths)) if not c.startswith(OWN[:-3]))


def kept(text):
    return set(re.findall(r"^-keep class ([A-Za-z0-9_.$]+) \{", text, re.M))


def check(rules_path, paths):
    keep = kept(open(rules_path).read())
    missing = sorted(c for c in classes(paths) if c not in keep and not c.startswith(OWN[:-3]))
    for c in missing:
        print("not kept: %s (named by a native library: write the rules again)" % c)
    return 1 if missing else 0


def main(argv):
    if len(argv) >= 3 and argv[1] == "rules":
        sys.stdout.write(rules(argv[2:]))
        return 0
    if len(argv) >= 4 and argv[1] == "check":
        return check(argv[2], argv[3:])
    sys.stderr.write(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))

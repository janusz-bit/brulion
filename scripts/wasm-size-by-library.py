#!/usr/bin/env python3
"""A wasm module's code by the static library each function came from (docs/ATRAMENT.md "M5 in the
browser"): the code section's function bodies, named by the module's name section (a link with
--profiling-funcs), each name looked up among the symbols the libraries under --libs define
(llvm-nm of every .a). Prints bytes per library, largest first; --stripped FILE writes the module
without its custom sections (names, debug info): what a release ships.

    wasm-size-by-library.py module.wasm --libs DIR [DIR…] [--stripped out.wasm] [--top 25]
"""
import argparse
import os
import shutil
import subprocess
import sys


def leb(data, pos):
    result = shift = 0
    while True:
        b = data[pos]
        pos += 1
        result |= (b & 0x7F) << shift
        shift += 7
        if not b & 0x80:
            return result, pos


def sections(data):
    if data[:4] != b'\0asm':
        raise SystemExit('not a wasm module')
    pos = 8
    while pos < len(data):
        sid = data[pos]
        size, start = leb(data, pos + 1)
        yield sid, start, start + size, pos
        pos = start + size


def imported_functions(data, start):
    count, pos = leb(data, start)
    funcs = 0
    for _ in range(count):
        for _ in range(2):  # module, field names
            n, pos = leb(data, pos)
            pos += n
        kind = data[pos]
        pos += 1
        if kind == 0:  # function: type index
            _, pos = leb(data, pos)
            funcs += 1
        elif kind == 1:  # table: elem type, limits
            pos += 1
            flags, pos = leb(data, pos)
            _, pos = leb(data, pos)
            if flags & 1:
                _, pos = leb(data, pos)
        elif kind == 2:  # memory: limits
            flags, pos = leb(data, pos)
            _, pos = leb(data, pos)
            if flags & 1:
                _, pos = leb(data, pos)
        elif kind == 3:  # global: type, mutability
            pos += 2
        elif kind == 4:  # tag
            pos += 1
            _, pos = leb(data, pos)
        else:
            raise SystemExit(f'unknown import kind {kind}')
    return funcs


def body_sizes(data, start):
    count, pos = leb(data, start)
    sizes = []
    for _ in range(count):
        size, body = leb(data, pos)
        sizes.append(size)
        pos = body + size
    return sizes


def function_names(data, start, end):
    names = {}
    name_len, pos = leb(data, start)
    if data[pos:pos + name_len] != b'name':
        return None
    pos += name_len
    while pos < end:
        sub = data[pos]
        size, body = leb(data, pos + 1)
        if sub == 1:
            count, p = leb(data, body)
            for _ in range(count):
                index, p = leb(data, p)
                n, p = leb(data, p)
                names[index] = data[p:p + n].decode('utf-8', 'replace')
                p += n
        pos = body + size
    return names


def library_symbols(dirs):
    nm = shutil.which('llvm-nm') or shutil.which('emnm')
    if not nm:
        raise SystemExit('llvm-nm (or emnm) not found: run inside emsdk_env.sh')
    owner = {}
    for root in dirs:
        for base, _, files in os.walk(root):
            for f in files:
                if not f.endswith('.a'):
                    continue
                lib = os.path.splitext(f)[0].removeprefix('lib')
                # (Demangled, as the name section has them with --profiling-funcs.)
                out = subprocess.run([nm, '--defined-only', '--demangle', '-j', os.path.join(base, f)],
                                     capture_output=True, text=True).stdout
                for sym in out.splitlines():
                    if sym and not sym.endswith(':'):
                        owner.setdefault(sym, lib)
    return owner


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('module')
    ap.add_argument('--libs', nargs='+', default=[])
    ap.add_argument('--stripped')
    ap.add_argument('--top', type=int, default=25)
    args = ap.parse_args()
    data = open(args.module, 'rb').read()
    imports = 0
    sizes = []
    names = {}
    keep = [data[:8]]
    for sid, start, end, header in sections(data):
        if sid == 2:
            imports = imported_functions(data, start)
        elif sid == 10:
            sizes = body_sizes(data, start)
        elif sid == 0:
            found = function_names(data, start, end)
            if found is not None:
                names = found
        if sid != 0:
            keep.append(data[header:end])
    if args.stripped:
        open(args.stripped, 'wb').write(b''.join(keep))
    owner = library_symbols(args.libs) if args.libs else {}
    by_lib = {}
    unnamed = 0
    for i, size in enumerate(sizes):
        name = names.get(imports + i)
        if name is None:
            unnamed += size
            continue
        lib = owner.get(name, '(other: libc, libc++, Emscripten, generated)')
        by_lib[lib] = by_lib.get(lib, 0) + size
    total = sum(sizes)
    print(f'code: {total} B in {len(sizes)} functions' + (f' ({unnamed} B unnamed)' if unnamed else ''))
    for lib, size in sorted(by_lib.items(), key=lambda kv: -kv[1])[:args.top]:
        print(f'{size:>10} B  {100 * size / total:5.1f} %  {lib}')
    return 0


if __name__ == '__main__':
    sys.exit(main())

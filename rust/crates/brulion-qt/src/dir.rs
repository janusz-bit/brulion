//! `QDir::cleanPath()` and `QDir::filePath()`.

/// `QDir::cleanPath` (Unix: '/' the only separator; `qt_normalizePathSegments` ported): no empty
/// or "." segments, ".." resolved where it can be — a ".." above the root stays ("/../a"), as
/// Qt keeps it —, no trailing '/' but for the root; "." for a path that comes to nothing, "" for
/// "".
pub fn clean_path(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let mut p = path.as_bytes().to_vec();
    let prefix = usize::from(p[0] == b'/');
    let n = p.len();
    // findStartOfNonNormalizedPath
    let mut i = prefix;
    let mut last_was_slash = true;
    while i < n {
        if last_was_slash && p[i] == b'.' {
            if i + 1 == n || p[i + 1] == b'/' {
                break;
            }
            if p[i + 1] == b'.' && (i + 2 == n || p[i + 2] == b'/') {
                break;
            }
        }
        if last_was_slash && p[i] == b'/' && i > 0 {
            i -= 1;
            break;
        }
        last_was_slash = p[i] == b'/';
        i += 1;
    }
    if i < n {
        let end = n;
        let (mut out, mut inp, mut start) = (i, i, prefix);
        loop {
            if p[inp] == b'/' {
                p[out] = p[inp];
                out += 1;
                inp += 1;
                while inp < end && p[inp] == b'/' {
                    inp += 1;
                }
            }
            let at = |k: usize| p.get(k).copied().filter(|_| k < end).unwrap_or(0);
            let kind = if at(inp) == b'.' {
                if inp + 1 == end || at(inp + 1) == b'/' {
                    1
                } else if at(inp + 1) == b'.' && (inp + 2 == end || at(inp + 2) == b'/') {
                    2
                } else {
                    0
                }
            } else {
                0
            };
            if kind == 0 {
                while inp < end && p[inp] != b'/' {
                    p[out] = p[inp];
                    out += 1;
                    inp += 1;
                }
            } else {
                let mut skip_tail = false;
                if kind == 2 {
                    if out == start {
                        p[out] = b'.';
                        p[out + 1] = b'.';
                        out += 2;
                        if inp + 2 != end {
                            p[out] = b'/';
                            out += 1;
                            inp += 1;
                        }
                        start = out;
                        inp += 2;
                        skip_tail = true;
                    } else {
                        if out > start {
                            out -= 1;
                        }
                        while out > start && p[out - 1] != b'/' {
                            out -= 1;
                        }
                        inp += 2;
                    }
                } else {
                    inp += 1;
                }
                if !skip_tail {
                    if inp != end && out > start && p[out - 1] == b'/' {
                        out -= 1;
                    }
                    if out == start {
                        if inp != end && p[inp] == b'/' {
                            inp += 1;
                        }
                        while prefix == 0 && inp != end && p[inp] == b'/' {
                            inp += 1;
                        }
                    }
                }
            }
            if inp >= end {
                break;
            }
        }
        p.truncate(out);
        if p.is_empty() {
            p = b".".to_vec();
        }
    }
    if p.len() > 1 && p.ends_with(b"/") {
        p.pop();
    }
    String::from_utf8(p).unwrap_or_default()
}

/// `QDir(dir).filePath(name)`: `name` itself when it is absolute, else `dir` (`"."` for an empty
/// one) and `name` joined with one "/" (not cleaned: [`clean_path`] does that).
pub fn dir_file_path(dir: &str, name: &str) -> String {
    let dir = if dir.is_empty() { "." } else { dir };
    if name.starts_with('/') {
        name.to_owned()
    } else if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_qt() {
        // tst_qdir.cpp's cleanPath rows (the non-Windows ones), then Brulion's.
        for (path, clean) in [
            ("/Users/sam/troll/qt4.0//..", "/Users/sam/troll"),
            ("/Users/sam////troll/qt4.0//..", "/Users/sam/troll"),
            ("/", "/"),
            ("/path/..", "/"),
            ("/..", "/.."),
            ("../.", ".."),
            ("../..", "../.."),
            ("d:\\a\\bc\\def\\..", "d:\\a\\bc\\def\\.."),
            ("d:\\a\\bc\\def\\../../..", ".."),
            (".//file1.txt", "file1.txt"),
            ("/foo/bar/..//file1.txt", "/foo/file1.txt"),
            ("//", "/"),
            ("/:/", "/:"),
            ("ab/a/", "ab/a"),
            ("c://", "c:"),
            ("c://foo", "c:/foo"),
            ("//c:/foo", "/c:/foo"),
            ("foo/..", "."),
            ("foo/../", "."),
            ("/foo/./bar", "/foo/bar"),
            ("./foo/..", "."),
            ("./foo/../", "."),
            (":/prefix/foo.bar", ":/prefix/foo.bar"),
            ("://prefix/..//prefix/foo.bar", ":/prefix/foo.bar"),
            ("/a//b/./c/../d/", "/a/b/d"),
            ("/../a", "/../a"),
            ("./a//b/", "a/b"),
            (".", "."),
            ("a/../..", ".."),
            ("", ""),
            ("żółw/./gęś/../", "żółw"),
        ] {
            assert_eq!(clean_path(path), clean, "{path:?}");
        }
    }

    #[test]
    fn file_paths() {
        for (dir, name, path) in [
            ("/opt/codex", "auth.json", "/opt/codex/auth.json"),
            ("/opt/codex/", "auth.json", "/opt/codex/auth.json"),
            ("/", "x", "/x"),
            ("", ".claude", "./.claude"),
            ("żółw", "gęś.md", "żółw/gęś.md"),
            ("/a", "/b/c", "/b/c"),
        ] {
            assert_eq!(dir_file_path(dir, name), path, "{dir:?} {name:?}");
        }
    }
}

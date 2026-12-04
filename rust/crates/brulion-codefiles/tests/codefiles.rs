//! The rows of `tests/core/codefiles/tst_codefiles.cpp`: the fuzzy matcher, the index (a folder
//! in memory lent as `WalkFs` for the walk), the viewer's reading (a file in memory lent as
//! `ViewerFs`), file links, @- and #-mentions, dropped files and review comments. Positions and
//! carets are byte offsets here (the same numbers as the C++'s for ASCII text).

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;

use brulion_codefiles::*;

fn name_start_of(path: &str) -> usize {
    path.rfind('/').map_or(0, |s| s + 1)
}

fn score(query: &str, path: &str) -> i32 {
    score_path(&prepare_query(query), path, name_start_of(path))
}

fn fold(c: char) -> char {
    char::from_u32(u32::from(fold_unit(c as u32 as u16))).unwrap()
}

#[test]
fn folds_polish_letters() {
    assert_eq!(fold('Ż'), 'z');
    assert_eq!(fold('ł'), 'l');
    assert_eq!(fold('Ł'), 'l');
    assert_eq!(fold('ó'), 'o');
    assert_eq!(fold('É'), 'e');
    assert_eq!(fold('A'), 'a');
    assert_eq!(fold('/'), '/');
    assert_eq!(fold('Ж'), 'ж');
}

#[test]
fn matches() {
    let rows = [
        ("mncp", "src/main.cpp", true),
        ("srcapp", "src/app/main.cpp", true),
        ("pcm", "src/main.cpp", false),
        ("MAIN", "src/main.cpp", true),
        ("zolw", "notatki/Żółw.md", true),
        ("żółw", "notatki/Zolw.md", true),
        ("main cpp", "src/main.cpp", true),
        ("app/ma", "src/app/main.cpp", true),
        ("mainmainmain", "main", false),
        ("a", "", false),
        ("", "a.txt", true),
        ("   ", "a.txt", true),
        ("жук", "docs/Жук.txt", true),
        ("🐢", "a/🐢.md", true),
    ];
    for (query, path, matches) in rows {
        assert_eq!(score(query, path) > 0, matches, "{query} {path}");
        let m = match_path(&prepare_query(query), path, name_start_of(path));
        assert_eq!(m.score, score(query, path));
        let q = prepare_query(query);
        if matches && !q.is_empty() {
            // One position a character of the query (both halves of an emoji at its start).
            let folded: Vec<char> = q.folded().chars().collect();
            let distinct: Vec<usize> = {
                let mut d = m.positions.clone();
                d.dedup();
                d
            };
            assert_eq!(distinct.len(), folded.len(), "{query} {path}");
            for (i, &p) in distinct.iter().enumerate() {
                let c = path[p..].chars().next().unwrap();
                if u32::from(c) <= 0xFFFF {
                    assert_eq!(fold(c), folded[i], "{query} {path}");
                }
                if i > 0 {
                    assert!(p > distinct[i - 1]);
                }
            }
        } else {
            assert!(m.positions.is_empty());
        }
    }
}

#[test]
fn ranks() {
    let rows = [
        ("main", "src/main.cpp", "main/other.cpp"),
        ("main", "src/main.cpp", "src/mainwindow.cpp"),
        ("chat", "qml/ChatView.qml", "qml/BChatterView.qml"),
        ("view", "src/view.cpp", "src/v_i_e_w.cpp"),
        ("cv", "qml/CodeView.qml", "qml/actives.qml"),
        ("gcp", "qml/GitChangesPanel.qml", "qml/gochopper.qml"),
        ("sapm", "src/app/main.cpp", "xsxaxpxm/a.cpp"),
        ("readme", "README.md", "docs/old/README.md"),
        ("View", "a/View.qml", "a/view.qml"),
        ("app/main", "src/app/main.cpp", "src/apple/x/main.cpp"),
        ("zolw", "Żółw.md", "z/o/l/w.md"),
        ("fbt", "foo-bar.test.ts", "fabtx.ts"),
    ];
    for (query, better, worse) in rows {
        let (b, w) = (score(query, better), score(query, worse));
        assert!(b > 0 && w > 0, "{b} {w}");
        assert!(b > w, "{query}: {better} ({b}) ≤ {worse} ({w})");
    }
}

#[test]
fn name_positions() {
    let path = "main/src/main.cpp";
    let m = match_path(&prepare_query("main"), path, name_start_of(path));
    assert!(m.in_name);
    assert_eq!(m.positions, [9, 10, 11, 12]);
    let p2 = "aaa/b_ar.txt";
    let m2 = match_path(&prepare_query("ar"), p2, name_start_of(p2));
    assert_eq!(m2.positions, [6, 7]);
}

#[test]
fn limits() {
    assert_eq!(
        score(&"a".repeat(MAX_QUERY_LENGTH + 1), &"a".repeat(200)),
        0
    );
    assert_eq!(score("a", &"a".repeat(MAX_PATH_LENGTH + 1)), 0);
    assert!(score("a", &"a".repeat(MAX_PATH_LENGTH)) > 0);
    assert!(score("az", &format!("a{}z", "x".repeat(400))) > 0);
}

#[test]
fn clean_paths() {
    let rows = [
        ("src/a.cpp", "src/a.cpp"),
        ("./src/a.cpp", "src/a.cpp"),
        ("src/", "src"),
        ("src\\a.cpp", "src/a.cpp"),
        ("/etc/passwd", ""),
        ("C:/x", ""),
        ("src/../../x", ""),
        ("src/./x", ""),
        ("src//x", ""),
        ("a\nb", ""),
        ("", ""),
        ("notatki/żółw ą.md", "notatki/żółw ą.md"),
    ];
    for (path, clean) in rows {
        assert_eq!(clean_relative_path(path), clean, "{path:?}");
    }
}

#[test]
fn from_git_output() {
    let out = b"src/app/main.cpp\0src/app/qml/Main.qml\0README.md\0docs/\xc5\xbc\xc3\xb3\xc5\x82w.md\0../escape\0/abs\0\0src/app/main.cpp\0last-without-nul";
    let index = FileIndex::from_nul_separated(out, DEFAULT_MAX_ENTRIES);
    assert_eq!(index.file_count(), 5);
    assert_eq!(index.folder_count(), 4);
    assert!(!index.truncated());
    assert!(index.contains("docs/żółw.md"));
    assert!(index.contains("src/app"));
    assert!(index.is_folder(index.find("src/app").unwrap()));
    assert!(!index.is_folder(index.find("README.md").unwrap()));
    assert!(index.contains("last-without-nul"));
    assert!(!index.contains("../escape"));
    assert!(!index.contains("/abs"));
    assert_eq!(index.find("nope"), None);
    assert_eq!(
        index.name(index.find("src/app/qml/Main.qml").unwrap()),
        "Main.qml"
    );
    for i in 1..index.len() {
        assert!(brulion_util::strings::utf16_cmp(index.path(i - 1), index.path(i)).is_lt());
    }
    assert_eq!(index.files().len(), 5);
}

#[test]
fn search() {
    let index = FileIndex::from_paths(
        &[
            "src/app/main.cpp",
            "src/app/qml/Main.qml",
            "src/main/other.cpp",
            "README.md",
            "docs/Żółw.md",
        ],
        DEFAULT_MAX_ENTRIES,
    );
    let hits = index.search("main", 10, Kinds::Files);
    assert!(hits.len() >= 3);
    assert_eq!(index.path(hits[0].entry), "src/app/main.cpp");
    assert_eq!(index.path(hits[1].entry), "src/app/qml/Main.qml");
    assert_eq!(hits[0].positions, [8, 9, 10, 11]);
    let hits = index.search("main", 10, Kinds::Folders);
    assert_eq!(hits.len(), 1);
    assert_eq!(index.path(hits[0].entry), "src/main");
    assert_eq!(index.search("main", 2, Kinds::All).len(), 2);
    assert_eq!(index.search("main", 0, Kinds::All).len(), 0);
    assert_eq!(index.search("zolw", 5, Kinds::All).len(), 1);
    assert_eq!(index.search("qqqq", 5, Kinds::All).len(), 0);
    let hits = index.search("", 3, Kinds::All);
    assert_eq!(hits.len(), 3);
    assert_eq!(index.path(hits[0].entry), "README.md");
    assert_eq!(index.path(hits[1].entry), "docs");
    assert_eq!(index.path(hits[2].entry), "src");
    let hits = index.search("", 1, Kinds::Files);
    assert_eq!(index.path(hits[0].entry), "README.md");
}

#[test]
fn shape_of_text() {
    let rows: [(&[u8], &str, bool, bool, bool); 7] = [
        (b"a\nb\n", "\n", false, true, false),
        (b"a\r\nb\r\n", "\r\n", false, true, false),
        (b"a\rb", "\r", false, false, false),
        (
            b"\xef\xbb\xbf\xc5\xbc\xc3\xb3\xc5\x82w",
            "\n",
            true,
            false,
            false,
        ),
        (b"", "\n", false, false, false),
        (b"a\r\nb\nc\n", "\r\n", false, true, false),
        (b"a\xff\n", "\n", false, true, true),
    ];
    for (bytes, newline, bom, final_newline, lossy) in rows {
        let s = shape_of(bytes);
        assert_eq!(
            (s.newline, s.bom, s.final_newline, s.lossy),
            (newline, bom, final_newline, lossy)
        );
    }
}

#[test]
fn encodes_edited() {
    let crlf = TextShape {
        newline: "\r\n",
        final_newline: true,
        ..TextShape::default()
    };
    assert_eq!(
        encode_edited("a\nżółw", &crlf),
        b"a\r\n\xc5\xbc\xc3\xb3\xc5\x82w\r\n"
    );
    assert_eq!(encode_edited("a\r\nb\rc\n", &crlf), b"a\r\nb\r\nc\r\n");
    let bare = TextShape {
        final_newline: false,
        bom: true,
        ..TextShape::default()
    };
    assert_eq!(encode_edited("x", &bare), b"\xef\xbb\xbfx");
    assert_eq!(encode_edited("x\n", &bare), b"\xef\xbb\xbfx\n");
    assert_eq!(encode_edited("", &TextShape::default()), b"");
    let file = b"int a;\r\n\r\nint b;";
    assert_eq!(encode_edited("int a;\n\nint b;", &shape_of(file)), file);
}

#[test]
fn table_separators() {
    let rows = [
        ("dane/a.tsv", "a,b;c", Some('\t')),
        ("a.csv", "imię,nazwisko,wiek", Some(',')),
        ("A.CSV", "imię;nazwisko;\"miasto, kraj\"", Some(';')),
        ("a.csv", "a\tb\tc", Some('\t')),
        ("a.csv", "żółw", Some(',')),
        ("a.csv", "\"a,b,c\";d;e", Some(';')),
        ("a.txt", "a,b", None),
        ("", "a,b", None),
    ];
    for (path, line, separator) in rows {
        assert_eq!(table_separator(path, line), separator, "{path} {line}");
    }
}

#[test]
fn folders_to_watch() {
    let index = FileIndex::from_paths(
        &[
            "src/app/main.cpp",
            "src/app/qml/Main.qml",
            "README.md",
            "docs/Żółw.md",
        ],
        DEFAULT_MAX_ENTRIES,
    );
    assert_eq!(index.folders(10), ["docs", "src", "src/app", "src/app/qml"]);
    assert_eq!(index.folders(2), ["docs", "src"]);
    assert!(index.folders(0).is_empty());
    assert!(FileIndex::default().folders(5).is_empty());
}

#[test]
fn bounded() {
    let files: Vec<String> = (0..100).map(|i| format!("d{i:03}/f.txt")).collect();
    let index = FileIndex::from_paths(&files, 50);
    assert!(index.truncated());
    assert!(index.len() <= 50);
    assert_eq!(index.file_count(), index.folder_count());
    assert!(index.contains("d000/f.txt"));
    assert!(!index.contains("d099/f.txt"));
    assert_eq!(FileIndex::from_paths(&files, 0).len(), 0);
    let both = FileIndex::from_paths(&["lib", "lib/a.c"], DEFAULT_MAX_ENTRIES);
    assert_eq!(both.len(), 2);
    assert!(both.is_folder(both.find("lib").unwrap()));
    assert!(FileIndex::default().search("a", 5, Kinds::All).is_empty());
}

/// A folder tree in memory: path → is it a folder, is it a link.
struct Tree(BTreeMap<String, (bool, bool)>);

impl Tree {
    fn new(files: &[&str], dirs: &[&str], links: &[&str]) -> Tree {
        let mut t = BTreeMap::new();
        for f in files {
            let mut parent = String::new();
            for part in f.split('/').collect::<Vec<_>>().split_last().unwrap().1 {
                parent = if parent.is_empty() {
                    (*part).to_owned()
                } else {
                    format!("{parent}/{part}")
                };
                t.insert(parent.clone(), (true, false));
            }
            t.insert((*f).to_owned(), (false, false));
        }
        for d in dirs {
            t.insert((*d).to_owned(), (true, false));
        }
        for l in links {
            t.insert((*l).to_owned(), (true, true));
        }
        Tree(t)
    }
}

impl WalkFs for Tree {
    fn entries(&self, relative: &str) -> Vec<DirEntry> {
        self.0
            .iter()
            .filter(|(p, _)| {
                let parent = p.rfind('/').map_or("", |s| &p[..s]);
                parent == relative && !p.is_empty()
            })
            .map(|(p, &(is_dir, is_symlink))| DirEntry {
                name: p.rsplit('/').next().unwrap().to_owned(),
                is_dir,
                is_symlink,
            })
            .collect()
    }
}

#[test]
fn walk() {
    let tree = Tree::new(
        &[
            "README.md",
            ".env",
            "src/main.cpp",
            "src/żółw/a.txt",
            ".git/config",
            "node_modules/x/i.js",
            "build/a.o",
            "build-clang/b.o",
            "cmake-build-debug/c.o",
            ".cache/d",
            "dist/e.js",
            "srcbuild/kept.txt",
            "a/b/c/d/e.txt",
        ],
        &["empty"],
        &["link"],
    );
    let index = FileIndex::walk(&tree, DEFAULT_MAX_ENTRIES, None);
    for kept in [
        "README.md",
        ".env",
        "src/main.cpp",
        "src/żółw/a.txt",
        "srcbuild/kept.txt",
        "a/b/c/d/e.txt",
    ] {
        assert!(index.contains(kept), "{kept}");
    }
    for left in [
        ".git/config",
        "node_modules/x/i.js",
        "build/a.o",
        "build-clang/b.o",
        "cmake-build-debug/c.o",
        ".cache/d",
        "dist/e.js",
        "empty",
        "link/main.cpp",
    ] {
        assert!(!index.contains(left), "{left}");
    }
    let small = FileIndex::walk(&tree, 3, None);
    assert!(small.truncated());
    assert!(small.len() <= 3);
    let cancel = AtomicBool::new(true);
    assert_eq!(
        FileIndex::walk(&tree, DEFAULT_MAX_ENTRIES, Some(&cancel)).len(),
        0
    );
    assert_eq!(
        FileIndex::walk(&Tree::new(&[], &[], &[]), DEFAULT_MAX_ENTRIES, None).len(),
        0
    );
    assert!(skipped_folder(".github"));
    assert!(!skipped_folder("src"));
}

#[test]
fn big_tree() {
    let words = [
        "core", "app", "qml", "shell", "editor", "sync", "żółw", "util", "views", "tests",
    ];
    let mut out = Vec::new();
    let mut n = 0;
    'all: for a in 0..10 {
        for b in 0..10 {
            for c in 0..10 {
                for f in 0..50 {
                    if n >= 50_000 {
                        break 'all;
                    }
                    out.extend_from_slice(
                        format!(
                            "src/{}/{}{b}/{}_{c}/file{f}Name.cpp",
                            words[a], words[b], words[c]
                        )
                        .as_bytes(),
                    );
                    out.push(0);
                    n += 1;
                }
            }
        }
    }
    let started = std::time::Instant::now();
    let index = FileIndex::from_nul_separated(&out, DEFAULT_MAX_ENTRIES);
    let built = started.elapsed().as_millis();
    assert_eq!(index.file_count(), 50_000);
    let started = std::time::Instant::now();
    let hits = index.search("zolwfile42", 50, Kinds::Files);
    let queried = started.elapsed().as_millis();
    assert!(!hits.is_empty());
    assert!(index.name(hits[0].entry).starts_with("file42"));
    assert_eq!(index.search("f", 50, Kinds::Files).len(), 50);
    assert!(built < 20_000 && queried < 20_000, "{built} {queried}");
}

/// Files in memory.
struct Files(BTreeMap<&'static str, Option<Vec<u8>>>);

impl ViewerFs for Files {
    fn stat(&self, path: &str) -> FileStat {
        match self.0.get(path) {
            None => FileStat::Missing,
            Some(None) => FileStat::Folder,
            Some(Some(b)) => FileStat::File {
                size: b.len() as i64,
            },
        }
    }
    fn read_start(&self, path: &str, max: i64) -> Option<Vec<u8>> {
        let b = self.0.get(path)?.as_ref()?;
        Some(b[..b.len().min(max as usize)].to_vec())
    }
}

#[test]
fn reads_for_viewer() {
    let mut big = vec![b'a'; 100];
    big.push(b'\n');
    big.extend([b'b'; 100]);
    big.push(b'\n');
    let mut control = vec![1u8; 50];
    control.extend([b'a'; 50]);
    let fs = Files(BTreeMap::from([
        ("/p", None),
        (
            "/p/a.cpp",
            Some(b"\xEF\xBB\xBFint main() {}\n// \xc5\xbc\xc3\xb3\xc5\x82w\n".to_vec()),
        ),
        ("/p/b.bin", Some(b"ELF\0\x01\x02".to_vec())),
        ("/p/c.png", Some(b"not really".to_vec())),
        ("/p/big.txt", Some(big)),
        ("/p/control.txt", Some(control)),
        ("/p/esc.txt", Some(b"\x1b[31mred\x1b[0m\n".to_vec())),
        ("/p/bad.txt", Some(b"a\xff\xfe b\n".to_vec())),
    ]));
    let v = read_for_viewer(&fs, "/p/a.cpp", MAX_VIEW_BYTES);
    assert_eq!(v.kind, FileKind::Text);
    assert_eq!(v.text, "int main() {}\n// żółw\n");
    assert!(!v.truncated);
    assert_eq!(v.hash.len(), 20);
    assert_eq!(
        read_for_viewer(&fs, "/p/b.bin", MAX_VIEW_BYTES).kind,
        FileKind::Binary
    );
    assert_eq!(
        read_for_viewer(&fs, "/p/c.png", MAX_VIEW_BYTES).kind,
        FileKind::Picture
    );
    assert_eq!(
        read_for_viewer(&fs, "/p/nope", MAX_VIEW_BYTES).kind,
        FileKind::Missing
    );
    assert_eq!(
        read_for_viewer(&fs, "/p", MAX_VIEW_BYTES).kind,
        FileKind::Folder
    );
    assert_eq!(
        read_for_viewer(&fs, "/p/control.txt", MAX_VIEW_BYTES).kind,
        FileKind::Binary
    );
    assert_eq!(
        read_for_viewer(&fs, "/p/esc.txt", MAX_VIEW_BYTES).kind,
        FileKind::Text
    );
    let v = read_for_viewer(&fs, "/p/bad.txt", MAX_VIEW_BYTES);
    assert_eq!(v.kind, FileKind::Text);
    assert!(v.text.contains('\u{fffd}'));
    let v = read_for_viewer(&fs, "/p/big.txt", 150);
    assert!(v.truncated);
    assert_eq!(v.text, "a".repeat(100) + "\n");
    assert_eq!(v.size, 202);
    assert!(v.hash.is_empty());
    assert!(is_picture_name("x/Y.JPEG"));
    assert!(!is_picture_name("x/png"));
    assert!(looks_binary(b"a\0b"));
    assert!(!looks_binary("zażółć gęślą jaźń\n\t".as_bytes()));
    assert!(!looks_binary(b""));
}

#[test]
fn languages() {
    let rows = [
        ("src/a.cpp", "cpp"),
        ("src/a.h", "cpp"),
        ("Main.qml", "qml"),
        ("A.PY", "python"),
        ("src/CMakeLists.txt", "cmake"),
        ("Dockerfile", "dockerfile"),
        ("Dockerfile.dev", "dockerfile"),
        ("Makefile", "makefile"),
        (".gitignore", "gitignore"),
        ("flake.nix", "nix"),
        ("docs/Żółw.md", "markdown"),
        ("a.xyz", ""),
        ("LICENSE", ""),
    ];
    for (path, language) in rows {
        assert_eq!(language_for_path(path), language, "{path}");
    }
}

#[test]
fn file_links() {
    let rows = [
        ("src/a.cpp", "src/a.cpp", 0, 0, 0),
        ("src/a.cpp:12", "src/a.cpp", 12, 0, 0),
        ("src/a.cpp:12:5", "src/a.cpp", 12, 5, 0),
        ("src/a.cpp:12-20", "src/a.cpp", 12, 0, 20),
        ("src/a.cpp#L7", "src/a.cpp", 7, 0, 0),
        ("src/a.cpp#L7-L9", "src/a.cpp", 7, 0, 9),
        ("src/a.cpp#L7C3", "src/a.cpp", 7, 3, 0),
        ("/home/ala/p/a.cpp:3", "/home/ala/p/a.cpp", 3, 0, 0),
        (
            "file:///home/ala/p/%C5%BC%C3%B3%C5%82w.md#L2",
            "/home/ala/p/żółw.md",
            2,
            0,
            0,
        ),
        ("docs/%C5%BC%C3%B3%C5%82w%20a.md", "docs/żółw a.md", 0, 0, 0),
        ("./a.cpp:1", "./a.cpp", 1, 0, 0),
        ("a.cpp:x", "a.cpp:x", 0, 0, 0),
        ("a.cpp:0", "a.cpp:0", 0, 0, 0),
        ("C:/p/a.cpp:4", "C:/p/a.cpp", 4, 0, 0),
        ("README:12", "README", 12, 0, 0),
    ];
    for (link, path, line, column, end_line) in rows {
        let l = parse_file_link(link).unwrap_or_else(|| panic!("{link}"));
        assert_eq!(
            (l.path.as_str(), l.line, l.column, l.end_line),
            (path, line, column, end_line),
            "{link}"
        );
    }
}

#[test]
fn not_file_links() {
    for link in [
        "https://example.com/a.cpp",
        "mailto:ala@example.com",
        "brulion://open?page=x",
        "file://server/share/a.txt",
        "",
        "   ",
        "a\nb",
        "#L3",
    ] {
        assert!(parse_file_link(link).is_none(), "{link:?}");
    }
}

#[test]
fn inside_folder() {
    let rows = [
        ("src/a.cpp", "src/a.cpp"),
        ("/p/projekt/src/a.cpp", "src/a.cpp"),
        ("./src/../src/a.cpp", "src/a.cpp"),
        ("../other/a.cpp", ""),
        ("/etc/passwd", ""),
        ("/p/projekt2/a.cpp", ""),
        ("/p/projekt", ""),
        ("notatki/żółw.md", "notatki/żółw.md"),
    ];
    for (path, relative) in rows {
        assert_eq!(relative_inside("/p/projekt", path), relative, "{path}");
        assert_eq!(relative_inside("", path), "");
    }
}

#[test]
fn hash_mentions() {
    assert_eq!(hash_at("#", 1).start, Some(0));
    assert_eq!(hash_at("Zobacz #rab", 11).query, "rab");
    assert_eq!(hash_at("Zobacz #rab", 11).start, Some(7));
    assert_eq!(hash_at("(#12", 4).query, "12");
    assert_eq!(hash_at("a#b", 3).start, None);
    assert_eq!(hash_at("# Nagłówek", "# Nagłówek".len()).start, None);
    assert_eq!(hash_at("#żółw", "#żółw".len()).query, "żółw");
    assert_eq!(
        with_hash("Zobacz #rab dalej", 11, "#[Rabat dla klientów]").unwrap(),
        "Zobacz #[Rabat dla klientów] dalej"
    );
    assert_eq!(with_hash("Zobacz #12", 10, "#123").unwrap(), "Zobacz #123 ");
    assert_eq!(
        with_hash("Użyj #opu teraz", "Użyj #opu".len(), "").unwrap(),
        "Użyj teraz"
    );
    assert_eq!(with_hash("bez", 3, "#1"), None);
    assert_eq!(hash_end("Zobacz #rab", 11, "#[Rabat]"), 16);
    assert_eq!(
        hash_end("Użyj #opu teraz", "Użyj #opu".len(), ""),
        "Użyj ".len()
    );
    assert_eq!(hash_end("bez", 3, "#1"), 3);
    assert_eq!(hash_at("#a", 3).start, None); // (out of range)
    assert_eq!(hash_at("#a", 2).start, Some(0));
    assert_eq!(with_hash("Zobacz #12", 9, "#123").unwrap(), "Zobacz #123 ");
    assert_eq!(
        threads_named(
            "Jak w #[Rabat dla klientów] i #[Koszyk], znowu #[Rabat dla klientów]; #12 [x]"
        ),
        ["Rabat dla klientów", "Koszyk"]
    );
    assert!(threads_named("#[]").is_empty());
}

#[test]
fn mentions_at() {
    // (text, caret, start, query); carets and starts in bytes.
    let rows: [(&str, usize, Option<usize>, &str); 9] = [
        ("@src/ap", 7, Some(0), "src/ap"),
        ("Popraw @mai", 11, Some(7), "mai"),
        ("Zobacz @", 8, Some(7), ""),
        ("(@a.cpp", 7, Some(1), "a.cpp"),
        ("@notatki/żó", "@notatki/żó".len(), Some(0), "notatki/żó"),
        ("ala@example.com", 15, None, ""),
        ("@a.cpp i", 8, None, ""),
        ("@src/main.cpp", 4, Some(0), "src"),
        ("@a", 5, None, ""),
    ];
    for (text, caret, start, query) in rows {
        let m = mention_at(text, caret);
        assert_eq!(
            (m.start, m.query.as_str()),
            (start, query),
            "{text} {caret}"
        );
    }
}

#[test]
fn inserts_mentions() {
    assert_eq!(
        with_mention("Popraw @mai", 11, "src/main.cpp").unwrap(),
        "Popraw @src/main.cpp "
    );
    assert_eq!(mention_end("Popraw @mai", 11, "src/main.cpp"), 21);
    assert_eq!(
        with_mention("@src/ma i dalej", 4, "src/main.cpp").unwrap(),
        "@src/main.cpp i dalej"
    );
    assert_eq!(mention_end("@src/ma i dalej", 4, "src/main.cpp"), 14);
    assert_eq!(with_mention("@sr", 3, "src/").unwrap(), "@src/ ");
    assert_eq!(
        with_mention("@no", 3, "notatki/żółw ą.md").unwrap(),
        "@\"notatki/żółw ą.md\" "
    );
    assert_eq!(
        mention_end("@no", 3, "notatki/żółw ą.md"),
        "@\"notatki/żółw ą.md\" ".len()
    );
    assert_eq!(with_mention("abc", 3, "a"), None);
    assert_eq!(with_mention("@a", 2, ""), None);
    assert_eq!(mention_end("abc", 2, "x"), 2);
}

#[test]
fn mentioned_paths_in_message() {
    assert_eq!(
        mentioned_paths("Popraw @src/main.cpp i @docs/, potem @\"a b/ż.md\". (@x.h) @src/main.cpp"),
        ["src/main.cpp", "docs/", "a b/ż.md", "x.h"]
    );
    assert!(mentioned_paths("ala@example.com @ @\"niedomknięte").is_empty());
    assert_eq!(mentioned_paths("Czy @README.md?"), ["README.md"]);
    assert!(mentioned_paths("").is_empty());
}

#[test]
fn dropped_on_a_thread() {
    let (root, other, outside) = ("/tmp/sklep", "/tmp/zdjęcia", "/tmp/hosts");
    let main = format!("{root}/src/main.cpp");
    let turtle = format!("{other}/Żółw.PNG");
    let plan = format!("{root}/docs/plan rabatu.md");
    let logo = format!("{root}/logo.svg");
    let d = dropped_files(
        root,
        &[&main, &turtle, &plan, outside, &main, &logo, root, ""],
    );
    assert_eq!(d.pictures, [turtle.clone(), logo.clone()]);
    assert_eq!(
        d.text,
        format!("@src/main.cpp @\"docs/plan rabatu.md\" `{outside}` @./")
    );
    assert_eq!(
        mentioned_paths(&d.text),
        ["src/main.cpp", "docs/plan rabatu.md", "./"]
    );
    assert_eq!(dropped_files("", &[outside]).text, format!("`{outside}`"));
    assert!(dropped_files(root, &[]).text.is_empty());
    assert_eq!(
        dropped_files(root, &[&format!("{outside}a`b")]).text,
        format!("``{outside}a`b``")
    );
}

#[test]
fn review_comments() {
    assert_eq!(
        review_comment(
            "src/a.cpp",
            12,
            14,
            "int a;\nint b;\nint c;\n",
            "  Za dużo zmiennych.  "
        ),
        "src/a.cpp:12-14\n```cpp\nint a;\nint b;\nint c;\n```\nZa dużo zmiennych."
    );
    assert_eq!(
        review_comment("README", 3, 3, "x", ""),
        "README:3\n```\nx\n```"
    );
    assert_eq!(
        review_comment("a.md", 5, 2, "```js\nx\n```", "ok"),
        "a.md:2-5\n````markdown\n```js\nx\n```\n````\nok"
    );
    assert_eq!(
        review_label(&review_comment(
            "src/a.cpp",
            12,
            14,
            "int a;\n",
            "Za dużo zmiennych."
        )),
        "src/a.cpp:12-14 · Za dużo zmiennych."
    );
    assert_eq!(
        review_label(&review_comment("README", 3, 3, "x", "")),
        "README:3"
    );
    assert_eq!(
        review_label(&review_comment("a", 1, 1, "x", &"ż".repeat(80))),
        format!("a:1 · {}…", "ż".repeat(39))
    );
    assert_eq!(review_label("  "), "");
    assert_eq!(review_label("README:3"), "README:3");
    assert_eq!(review_label("a:1\nbez bloku"), "a:1");
    assert_eq!(
        review_label(&review_comment("a", 1, 1, "x", &"k".repeat(40))),
        format!("a:1 · {}", "k".repeat(40))
    );
    assert_eq!(
        review_label(&review_comment("a", 1, 1, "x", &"k".repeat(41))),
        format!("a:1 · {}…", "k".repeat(39))
    );
}

//! Ported from tests/core/util/tst_paths.cpp (every row).

use brulion_util::paths::{self, *};
use std::collections::HashSet;

#[test]
fn normalize_rows() {
    let rows: &[(&str, &str, &str)] = &[
        ("dots and empty segments", "/a//b/./c/../d.md", "a/b/d.md"),
        ("backslash", "a\\b", "a/b"),
        ("clean, as it is", "Projekty/Dom.md", "Projekty/Dom.md"),
        (
            "Polish, clean",
            "Zwierzęta/Żółw i łódź.md",
            "Zwierzęta/Żółw i łódź.md",
        ),
        (
            "decomposed to NFC",
            "Z\u{0307}o\u{0301}\u{0142}w.md",
            "Żółw.md",
        ),
        ("trailing slash", "Projekty/", "Projekty"),
        ("leading ./", "./Dom.md", "Dom.md"),
        ("a dot segment at the end", "a/.", "a"),
        ("up past the root", "../../a.md", "a.md"),
        ("up to nothing", "a/..", ""),
        ("dots inside a name stay", "a.b/..c/c..md", "a.b/..c/c..md"),
        ("empty", "", ""),
        ("only a slash", "/", ""),
        ("a space segment stays", "a/ /b", "a/ /b"),
    ];
    for (name, path, normalized) in rows {
        assert_eq!(normalize(path), *normalized, "{name}");
        assert_eq!(normalize(&normalize(path)), *normalized, "{name}");
    }
}

#[test]
fn strip_markdown_extension_rows() {
    let rows: &[(&str, &str, &str, &str)] = &[
        ("md", "Projekty/Dom.md", "Projekty/Dom", "Dom"),
        ("markdown, upper case", "Żółw.MARKDOWN", "Żółw", "Żółw"),
        ("Md", "a/Łąka.Md", "a/Łąka", "Łąka"),
        (
            "only the last one",
            "Notatka.md.md",
            "Notatka.md",
            "Notatka.md",
        ),
        (
            "another extension",
            "assets/plan.png",
            "assets/plan.png",
            "plan.png",
        ),
        ("md inside the name", "a.md/b.mdx", "a.md/b.mdx", "b.mdx"),
        ("no dot", "Projekty/md", "Projekty/md", "md"),
        ("only the extension", ".md", "", ""),
        ("empty", "", "", ""),
    ];
    for (name, path, stripped, title) in rows {
        assert_eq!(strip_markdown_extension(path), *stripped, "{name}");
        assert_eq!(page_title(path), *title, "{name}");
    }
}

#[test]
fn ignored() {
    assert!(is_ignored(".obsidian/app.json"));
    assert!(is_ignored("notes/.stversions/x.md"));
    assert!(is_ignored("notes/~syncthing~x.md.tmp"));
    assert!(!is_ignored("journals/2026-10-14.md"));
    // The app's own backup archives are no files of the notebook; a folder the user named so is.
    assert!(is_ignored(
        ".brulion-backups/Brulion-Notatnik-2026-12-13-172303.zip"
    ));
    assert!(!is_ignored(
        "Kopie zapasowe/Brulion-Notatnik-2026-12-13-172303.zip"
    ));
    assert!(!is_ignored("brulion-backups/Żółw.md"));
}

#[test]
fn ignored_under_every_name() {
    let tag = format!(".git{}/config", '\u{E0041}');
    let yes: Vec<(&str, &str)> = vec![
        ("as written", ".git/config"),
        ("deeper", "Projekty/.git/hooks/pre-commit"),
        ("the folder itself", ".obsidian"),
        ("upper case", ".GIT/hooks/pre-commit"),
        ("mixed case", ".Obsidian/plugins/x/main.js"),
        ("mixed case, deeper", "a/.Git/hooks/x"),
        ("the app's own folder", ".Brulion/secret.json"),
        ("the trash", ".TRASH/x.md"),
        ("a dot at the end (Windows drops it)", ".git./config"),
        ("dots and spaces at the end", ".git. ./config"),
        ("a space at the end", ".obsidian /app.json"),
        (
            "an NTFS stream of the folder",
            ".git::$INDEX_ALLOCATION/config",
        ),
        (
            "the index stream by name",
            ".git:$I30:$INDEX_ALLOCATION/config",
        ),
        ("any stream of a hidden folder", ".obsidian:x/app.json"),
        ("Windows' short name", "GIT~1/hooks/pre-commit"),
        ("short name, lower case", "git~1/config"),
        ("short name, another number", "GIT~4/config"),
        ("short name of a longer one", "OBSIDI~1/plugins/a/main.js"),
        ("short name with two digits", "OBSID~12/app.json"),
        ("short name by its hash", "GI1A2B~1/config"),
        ("short name by its hash, lower case", "ob0f3c~2/app.json"),
        ("short name of the app's folder", "BRULIO~1/x.json"),
        ("short name of the trash", "TRASH~1/x.md"),
        ("short name of node_modules", "NODE_M~1/x/index.js"),
        ("short name with a dot at the end", "GIT~1./config"),
        ("dotless i (NTFS: upper case I)", ".g\u{0131}t/config"),
        (
            "long s (upper case S, folded s)",
            ".ob\u{017F}idian/app.json",
        ),
        ("a zero-width joiner inside", ".g\u{200D}it/config"),
        ("a zero-width space before the dot", "\u{200B}.git/config"),
        ("a variation selector inside", ".obsi\u{FE0F}dian/app.json"),
        ("a tag character (outside the BMP)", tag.as_str()),
        (
            "a soft hyphen in a visible name",
            "log\u{00AD}seq/config.edn",
        ),
        ("visible, as written", "logseq/config.edn"),
        ("visible with a dot at the end", "node_modules./x.js"),
        (
            "visible with a stream type",
            "node_modules::$INDEX_ALLOCATION/x.js",
        ),
        ("Syncthing's patterns in upper case", ".STIGNORE"),
        ("a hidden temp file in mixed case", "a/.Brulion-Tmp-x"),
        ("a temp file", "a/.syncthing.x.md.tmp"),
        ("an office lock file", "a/.~lock.x.odt#"),
        ("a download in progress", "a/x.md.part"),
    ];
    let no: &[(&str, &str)] = &[
        ("a note", "Projekty/Dom.md"),
        ("Polish names", "Zwierzęta/Żółw i łódź.md"),
        (
            "a visible name in another case is a folder of notes",
            "Import/Logseq/Strona.md",
        ),
        ("... also all in upper case", "LOGSEQ/Strona.md"),
        ("a title that starts like a folder", "logseq: wskazówki.md"),
        ("a longer name", ".gitignore"),
        ("a longer folder name", ".github-notes/x.md"),
        ("a name that only contains one", "my.git/x.md"),
        ("git without its dot", "git/x.md"),
        ("a tilde elsewhere", "Plan~2026.md"),
        ("a number after a tilde, other letters", "NOTES~1/x.md"),
        ("a short name with an extension is a file's", "GIT~1.md"),
        ("too short for a short name", "G~1/x.md"),
        ("letters where the hash has hex digits", "GIXYZW~1/x.md"),
        ("no number after the tilde", "GIT~/x.md"),
        ("a hidden folder of the user's", ".archiwum/x.md"),
        ("a dot at a note's end", "Notatka./x.md"),
        (
            "an emoji with a variation selector",
            "Pomysły \u{2764}\u{FE0F}.md",
        ),
        ("a colon in a title", "Spotkanie 10:30.md"),
        ("empty", ""),
    ];
    for (name, path) in &yes {
        assert!(is_ignored(path), "{name}");
        if !path.is_empty() && !path.contains('/') {
            assert!(
                is_ignored(&format!("Notatki/{path}")) || is_temp_file(&path.to_lowercase()),
                "{name}"
            );
        }
    }
    for (name, path) in no {
        assert!(!is_ignored(path), "{name}");
        if !path.is_empty() {
            assert!(!is_ignored(&format!("Notatki/{path}")), "{name}");
        }
    }
}

#[test]
fn temp_files_keep_pcre_dollar() {
    // `$` of `^~syncthing~.*\.tmp$` also matched before a final line break; `.` takes none.
    assert!(is_temp_file("~syncthing~x.tmp"));
    assert!(is_temp_file("~syncthing~x.tmp\n"));
    assert!(!is_temp_file("~syncthing~x.tmp\n\n"));
    assert!(!is_temp_file("~syncthing~a\nb.tmp"));
    assert!(is_temp_file(".~lock.x.odt#"));
    assert!(!is_temp_file(".~lock.x.odt"));
    assert!(is_temp_file("Thumbs.db") && !is_temp_file("thumbs.db"));
}

#[test]
fn syncthing_conflict() {
    let c = parse_syncthing_conflict("a/Notatka.sync-conflict-20261014-101112-ABCDEFG.md").unwrap();
    assert_eq!(c.original, "a/Notatka.md");
    assert_eq!(c.time, "2026-10-14T10:11:12");
    assert_eq!(c.device, "ABCDEFG");
    assert!(parse_syncthing_conflict("a/Notatka.md").is_none());
    // More edges of the expression: no extension, a Polish name, the last marker, bad parts.
    let c = parse_syncthing_conflict("Żółw.sync-conflict-20261014-101112-ABC1234").unwrap();
    assert_eq!(c.original, "Żółw");
    let c = parse_syncthing_conflict(
        "x.sync-conflict-20261014-101112-ABCDEFG.sync-conflict-20261015-101112-ABCDEFG.md",
    )
    .unwrap();
    assert_eq!(c.original, "x.sync-conflict-20261014-101112-ABCDEFG.md");
    assert_eq!(c.time, "2026-10-15T10:11:12");
    assert!(parse_syncthing_conflict("x.sync-conflict-2026101-101112-ABCDEFG.md").is_none());
    assert!(parse_syncthing_conflict("x.sync-conflict-20261014-101112-abcdefg.md").is_none());
    assert!(parse_syncthing_conflict("x.sync-conflict-20261014-101112-ABCDEFG.tar.gz").is_none());
    assert!(is_conflict_copy(
        "a/Notatka.sync-conflict-20261014-101112-ABCDEFG.md"
    ));
    assert!(is_conflict_copy(
        "a/Notatka.conflict-laptop-20261014-101112.md"
    ));
    assert!(is_conflict_copy(
        "a/Notatka.CONFLICT-laptop-20261014-101112.MD"
    ));
    assert!(!is_conflict_copy("a.conflict-x/Notatka.md"));
    assert!(!is_conflict_copy("a/Notatka.conflict-laptop.txt"));
}

#[test]
fn picture_paths() {
    let rows: &[(&str, bool)] = &[
        ("assets/foto.JPG", true),
        ("assets/zdjęcie z wakacji.jpeg", true),
        ("assets/żółw.png", true),
        ("animacja.gif", true),
        ("assets/łąka.WebP", true),
        ("assets/plan-mieszkania.svg", true),
        ("skan.bmp", true),
        ("zdj.avif", true),
        ("assets/favicon.ico", true),
        ("notatka.md", false),
        ("assets/archiwum.zip", false),
        ("assets/umowa.pdf", false),
        ("assets/mapa.svgz", false),
        ("IMG_0001.heic", false),
        ("assets/svg", false),
        ("assets/.png", false),
        ("zdjęcia.png/opis.md", false),
        ("", false),
    ];
    for (path, picture) in rows {
        assert_eq!(is_picture_path(path), *picture, "{path}");
    }
}

#[test]
fn pdf_paths() {
    let rows: &[(&str, bool)] = &[
        ("assets/umowa.pdf", true),
        ("Wykład ąę.PDF", true),
        ("Ćwiczenia.Pdf", true),
        (".pdf", true),
        ("Studia/Fizyka – wykład 3/slajdy żółw.pdf", true),
        ("notatka.pdf.md", false),
        ("pdf", false),
        ("folder.pdf/notatka.md", false),
        ("", false),
        ("plik.pdfx", false),
        ("assets/skan.png", false),
    ];
    for (path, pdf) in rows {
        assert_eq!(is_pdf_path(path), *pdf, "{path}");
        if *pdf {
            assert!(!is_picture_path(path));
        }
    }
}

#[test]
fn media_paths() {
    let rows: &[(&str, bool, bool)] = &[
        ("assets/nagranie.mp3", true, false),
        ("Nagrania/Wykład żółwia.MP3", true, false),
        ("dźwięk.wav", true, false),
        ("assets/Nagranie 2026-11-20 18.30.m4a", true, false),
        ("notatka głosowa.Ogg", true, false),
        ("rozmowa.3gp", true, false),
        ("koncert.flac", true, false),
        ("assets/głos.opus", true, false),
        ("x.oga", true, false),
        ("x.aac", true, false),
        ("assets/film.mp4", false, true),
        ("assets/ekran.webm", false, true),
        ("x.ogv", false, true),
        ("IMG_0042.MOV", false, true),
        ("wakacje ąę.mkv", false, true),
        ("x.m4v", false, true),
        ("nagranie.mp3.md", false, false),
        ("mp3", false, false),
        ("assets/.mp4", false, false),
        ("film.mp4/opis.md", false, false),
        ("assets/okładka.png", false, false),
        ("assets/umowa.pdf", false, false),
        ("melodia.mid", false, false),
        ("", false, false),
    ];
    for (path, audio, video) in rows {
        assert_eq!(is_audio_path(path), *audio, "{path}");
        assert_eq!(is_video_path(path), *video, "{path}");
        assert_eq!(is_media_path(path), *audio || *video, "{path}");
        if *audio || *video {
            assert!(!is_picture_path(path) && !is_pdf_path(path));
        }
    }
}

#[test]
fn media_extensions() {
    let audio = &AUDIO_EXTENSIONS;
    let video = &VIDEO_EXTENSIONS;
    for e in [".mp3", ".webm", ".wav", ".m4a", ".ogg", ".3gp", ".flac"] {
        assert!(audio.contains(&e) || video.contains(&e), "{e}");
    }
    for e in [".mp4", ".webm", ".ogv", ".mov", ".mkv"] {
        assert!(video.contains(&e), "{e}");
    }
    for e in audio {
        assert!(
            e.starts_with('.') && *e == e.to_lowercase() && !video.contains(e),
            "{e}"
        );
        assert!(
            is_audio_path(&format!("Nagrania/GŁOS{}", e.to_uppercase())),
            "{e}"
        );
    }
    for e in video {
        assert!(
            e.starts_with('.') && *e == e.to_lowercase() && is_video_path(&format!("f{e}")),
            "{e}"
        );
    }
}

#[test]
fn picture_extensions() {
    let ext = &PICTURE_EXTENSIONS;
    assert!(ext.len() >= 9);
    assert_eq!(ext.iter().collect::<HashSet<_>>().len(), ext.len());
    for e in ext {
        assert!(e.starts_with('.') && *e == e.to_lowercase(), "{e}");
        assert!(is_picture_path(&format!("assets/obraz{e}")), "{e}");
        assert!(
            is_picture_path(&format!("assets/OBRAZ{}", e.to_uppercase())),
            "{e}"
        );
    }
    assert!(ext.contains(&".ico"));
    assert!(!ext.contains(&".md"));
}

#[test]
fn attachment_extension_rows() {
    let rows: &[(&str, &str, bool)] = &[
        ("png", ".png", true),
        ("upper case", ".PDF", true),
        ("letters and digits", ".mp3", true),
        ("a letter and a digit", ".v2", true),
        ("ten letters", ".excalidraw", true),
        ("eleven letters", ".abcdefghijk", false),
        ("markdown", ".md", false),
        ("markdown upper case", ".MD", false),
        ("markdown long", ".markdown", false),
        ("none", "", false),
        ("only the dot", ".", false),
        ("no dot", "png", false),
        ("Dr. Smith", ". smith", false),
        ("date: Raporty/2026.10", ".10", false),
        ("version: v1.2", ".2", false),
        ("a Polish letter", ".ż", false),
        ("Polish letters among ASCII", ".łódź", false),
        ("punctuation", ".a-b", false),
    ];
    for (name, ext, attachment) in rows {
        assert_eq!(is_attachment_extension(ext), *attachment, "{name}");
        if *attachment {
            assert!(
                is_attachment_extension(&extension(&format!("assets/plan{ext}"))),
                "{name}"
            );
        }
    }
}

#[test]
fn unique_path_rows() {
    let taken: HashSet<&str> = ["żółw.md", "żółw 2.md"].into();
    assert_eq!(
        paths::unique_path("żółw.md", |p| taken.contains(p)),
        "żółw 3.md"
    );
    assert_eq!(
        paths::unique_path("wolny.md", |p| taken.contains(p)),
        "wolny.md"
    );
    // (The C++ appends the extension in lower case.)
    let taken: HashSet<&str> = ["Plan.MD"].into();
    assert_eq!(
        paths::unique_path("Plan.MD", |p| taken.contains(p)),
        "Plan 2.md"
    );
    let taken: HashSet<&str> = ["Folder"].into();
    assert_eq!(
        paths::unique_path("Folder", |p| taken.contains(p)),
        "Folder 2"
    );
}

#[test]
fn sanitize() {
    assert_eq!(
        sanitize_file_name("  Zakupy: ser/mleko?  "),
        "Zakupy ser mleko"
    );
    assert_eq!(sanitize_file_name("..."), "Untitled");
    assert_eq!(sanitize_file_name(". .x"), "x");
    assert_eq!(
        sanitize_file_name("Z\u{0307}ółw\t#tag [[link]]"),
        "Żółw tag link"
    );
    // At most 180 UTF-16 units, never half an emoji.
    let long = format!("{}😀", "a".repeat(179));
    assert_eq!(sanitize_file_name(&long), "a".repeat(179));
    let long = format!("{}😀b", "a".repeat(178));
    assert_eq!(sanitize_file_name(&long), format!("{}😀", "a".repeat(178)));
}

#[test]
fn small_helpers() {
    assert_eq!(dirname("a/b/c.md"), "a/b");
    assert_eq!(dirname("c.md"), "");
    assert_eq!(basename("a/b/c.md"), "c.md");
    assert_eq!(extension("a/b/c.MD"), ".md");
    assert_eq!(extension("a/.hidden"), "");
    assert_eq!(extension("a.b/c"), "");
    assert!(is_markdown("Notatka.Markdown") && !is_markdown("Notatka.txt"));
    assert!(is_base_path("Żółć/QA-Tablica.base") && is_base_path("Duże/PROJEKTY.BASE"));
    assert!(!is_base_path("Notatka.base.md") && !is_base_path("a/.base"));
    assert!(!is_base_path("baza") && !is_base_path("plik.basex"));
    assert_eq!(join("", "a/../b"), "b");
    assert_eq!(join("Projekty", "./Dom.md"), "Projekty/Dom.md");
    assert_eq!(join("Projekty/", ""), "Projekty");
}

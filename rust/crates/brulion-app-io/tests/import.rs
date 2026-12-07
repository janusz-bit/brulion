//! Integration tests for `fileexchange`, `importtexts`, and `importcontroller`
//! (ported from `tests/app/io/tst_appio_import.cpp`).

use std::fs;
use std::path::Path;
use std::rc::Rc;

use brulion_app_io::fileexchange::{
    DISK_ARCHIVE_BYTES, DocumentProvider, FileGatherer, GatherEvent, GatherLimits, display_name_of,
    file_system_path_of, is_document_url, url_from_user_input,
};
use brulion_app_io::host::{PickCollector, WorkspaceHost, local_file_url};
use brulion_app_io::importcontroller::{
    ImportController, ImportEvent, ImportState, append_imported_journal, clean_target_folder,
    default_import_folder, imported_kind,
};
use brulion_app_io::testing::{FakeDocumentProvider, FakeWorkspace, TempDir};
use brulion_dates::UiLocale;
use brulion_io::files::{FileEntry, InputFile};
use brulion_io::importers::builtin_registry;
use brulion_io::zip::{ZipWriteOptions, write_zip};
use brulion_qurl::Url;
use brulion_vault::config::VaultConfig;

const K_TREE: &str =
    "content://com.android.externalstorage.documents/tree/primary%3ADownload%2FSejf";
const K_TREE_ROOT: &str = "content://com.android.externalstorage.documents/tree/primary%3ADownload%2FSejf/document/primary%3ADownload%2FSejf";

fn write_raw(path: &str, bytes: &[u8]) {
    let p = Path::new(path);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(p, bytes).expect("write fixture file");
}

fn text_file(path: &str, content: &str) -> InputFile {
    InputFile::new(path, content.as_bytes().to_vec())
}

fn logseq_graph() -> Vec<InputFile> {
    vec![
        text_file(
            "graf/logseq/config.edn",
            "{:journal/file-name-format \"yyyy_MM_dd\"}",
        ),
        text_file(
            "graf/journals/2026_10_14.md",
            "- Spotkanie z Łucją o źródłach\n- TODO kupić żółty ser\n",
        ),
        text_file(
            "graf/pages/Zakupy.md",
            "- mleko\n- chleb ![](../assets/paragon.png)\n",
        ),
        text_file("graf/pages/Pomysły.md", "- [[Zakupy]] na święta\n"),
        InputFile::new("graf/assets/paragon.png", b"\x89PNG\r\n\x1a\n".to_vec()),
    ]
}

fn obsidian_tree() -> Rc<FakeDocumentProvider> {
    let mut docs = FakeDocumentProvider::default();
    docs.add_tree(K_TREE, K_TREE_ROOT, "Sejf");
    let settings_uri = format!("{K_TREE_ROOT}%2F.obsidian");
    let app_json = docs.add_file(
        &format!("{settings_uri}%2Fapp.json"),
        "app.json",
        b"{}".to_vec(),
    );
    let settings_dir = docs.add_dir(&settings_uri, ".obsidian", vec![app_json]);
    let notes_uri = format!("{K_TREE_ROOT}%2FNotatki");
    let note1 = docs.add_file(
        &format!("{notes_uri}%2Fnote1.md"),
        "Zażółć gęślą jaźń.md",
        "# Jaźń\n\nZobacz [[Łódź]] ![[zdjęcie.png]]\n"
            .as_bytes()
            .to_vec(),
    );
    let note2 = docs.add_file(
        &format!("{notes_uri}%2Fnote2.md"),
        "Łódź.md",
        b"- Piotrkowska\n".to_vec(),
    );
    let notes_dir = docs.add_dir(&notes_uri, "Notatki", vec![note1, note2]);
    let img = docs.add_file(
        &format!("{K_TREE_ROOT}%2Fimg.png"),
        "zdjęcie.png",
        b"\x89PNG\r\n\x1a\n".to_vec(),
    );
    let git_uri = format!("{K_TREE_ROOT}%2F.git");
    let head = docs.add_file(
        &format!("{git_uri}%2FHEAD"),
        "HEAD",
        b"ref: refs/heads/main\n".to_vec(),
    );
    let git_dir = docs.add_dir(&git_uri, ".git", vec![head]);
    let online = docs.add_virtual(&format!("{K_TREE_ROOT}%2Fonline"), "Plan podróży");
    docs.add_child(K_TREE_ROOT, settings_dir);
    docs.add_child(K_TREE_ROOT, notes_dir);
    docs.add_child(K_TREE_ROOT, img);
    docs.add_child(K_TREE_ROOT, git_dir);
    docs.add_child(K_TREE_ROOT, online);
    Rc::new(docs)
}

fn paths_of(files: &[InputFile]) -> Vec<String> {
    let mut out: Vec<String> = files.iter().map(|f| f.path.clone()).collect();
    out.sort();
    out
}

fn gather_all(g: &mut FileGatherer) -> (Vec<InputFile>, Vec<String>, String) {
    for ev in g.run_to_completion() {
        if let GatherEvent::Finished {
            files,
            warnings,
            source_name,
            ..
        } = ev
        {
            return (files, warnings, source_name);
        }
    }
    panic!("FileGatherer did not emit Finished");
}

#[test]
fn append_journal_cases() {
    let cases: &[(&[u8], &[u8], &[u8])] = &[
        (
            b"- rano: kawa\n",
            "- spotkanie z Łucją\n".as_bytes(),
            "- rano: kawa\n\n## Import (Logseq)\n\n- spotkanie z Łucją\n".as_bytes(),
        ),
        (
            "- zażółć\r\n- gęślą\r\n".as_bytes(),
            "- jaźń\n".as_bytes(),
            "- zażółć\r\n- gęślą\r\n\r\n## Import (Logseq)\r\n\r\n- jaźń\r\n".as_bytes(),
        ),
        (
            "- dziś\n".as_bytes(),
            b"---\ntags: [import]\n---\n\n- z importu\n",
            "- dziś\n\n## Import (Logseq)\n\n- z importu\n".as_bytes(),
        ),
        (b"\n\n", b"- tylko import\n", b"- tylko import\n"),
        (b"- moje\n", b"---\na: 1\n---\n\n", b"- moje\n"),
        (
            b"- moje\n\n## Import (Logseq)\n\n- spotkanie\n",
            b"- spotkanie\n",
            b"- moje\n\n## Import (Logseq)\n\n- spotkanie\n",
        ),
        (
            "\u{FEFF}- ąę\n".as_bytes(),
            "- ść\n".as_bytes(),
            "\u{FEFF}- ąę\n\n## Import (Logseq)\n\n- ść\n".as_bytes(),
        ),
        (
            b"- ostatnia linia",
            b"- nowa",
            b"- ostatnia linia\n\n## Import (Logseq)\n\n- nowa\n",
        ),
    ];
    for &(existing, imported, expected) in cases {
        assert_eq!(
            append_imported_journal(existing, imported, "Logseq"),
            expected
        );
    }
}

#[test]
fn kinds_folders_and_clean_target_folder() {
    let config = VaultConfig::default();
    assert_eq!(
        imported_kind("journals/2026-10-14.md", false, &config),
        "journal"
    );
    assert_eq!(
        imported_kind("Import/Notion/Plan.md", false, &config),
        "page"
    );
    assert_eq!(imported_kind("Import/x.md", true, &config), "journal");
    assert_eq!(
        imported_kind("assets/Notion/zdjęcie.jpg", false, &config),
        "attachment"
    );
    assert_eq!(default_import_folder("Google Keep"), "Import/Google Keep");
    assert_eq!(
        default_import_folder("Roam Research"),
        "Import/Roam Research"
    );

    let cases: &[(&str, Option<&str>)] = &[
        ("Import/Notion", Some("Import/Notion")),
        ("/Import//Notion/", Some("Import/Notion")),
        ("Import\\Stare notatki", Some("Import/Stare notatki")),
        ("Archiwum/Zażółć gęślą", Some("Archiwum/Zażółć gęślą")),
        ("", Some("")),
        ("Import/../..", None),
        (".trash/x", None),
        (".brulion", None),
        ("Import/a:b", None),
        ("Imp*rt", None),
    ];
    for &(input, expected) in cases {
        assert_eq!(
            clean_target_folder(input).as_deref(),
            expected,
            "input={input}"
        );
    }
}

#[test]
fn importer_catalog_and_chosen_importer() {
    let mut c = ImportController::new();
    let list = c.importers();
    assert_eq!(list.len(), builtin_registry().importers().len());
    for card in &list {
        assert!(!card.how_to.is_empty(), "missing how_to for {}", card.id);
        assert!(
            !card.phone_how_to.is_empty(),
            "missing phone_how_to for {}",
            card.id
        );
        assert!(
            matches!(card.pick.as_str(), "files" | "folder" | "both" | "none"),
            "invalid pick {} for {}",
            card.pick,
            card.id
        );
        assert!(!card.file_types.is_empty());
    }
    let ids: Vec<&str> = list.iter().map(|i| i.id.as_str()).collect();
    assert!(ids.contains(&"notion") && ids.contains(&"keep") && ids.contains(&"ics"));
    assert!(c.name_filters().last().unwrap().contains('*'));
    assert!(c.chosen_importer().is_none());

    c.set_importer_id("evernote", None);
    assert_eq!(c.name_filters()[0], "Evernote (*.enex)");
    assert_eq!(c.target_folder(), "Import/Evernote");
    let chosen = c.chosen_importer().expect("evernote card");
    assert_eq!(chosen.id, "evernote");
    assert_eq!(chosen.file_types, vec!["*.enex"]);

    c.set_importer_id("nie-ma-takiego", None);
    assert!(c.importer_id().is_empty());
    assert!(c.chosen_importer().is_none());
}

#[test]
fn gather_local_folder_limits_and_cancel() {
    let tmp = TempDir::new("gather-local");
    let dir = tmp.file_path("Sejf Obsidiana");
    write_raw(&format!("{dir}/.obsidian/app.json"), b"{}");
    write_raw(
        &format!("{dir}/Notatki/Zażółć.md"),
        "- gęślą jaźń\n".as_bytes(),
    );
    write_raw(&format!("{dir}/.git/HEAD"), b"ref: refs/heads/main\n");
    write_raw(&format!("{dir}/node_modules/x/index.js"), b"x");
    write_raw(&format!("{dir}/duży.bin"), &[b'x'; 3000]);

    let mut g = FileGatherer::new();
    g.set_chunk_size(1);
    g.set_limits(GatherLimits {
        max_file_bytes: 2000,
        ..GatherLimits::default()
    });
    g.start(vec![Url::new(&local_file_url(&dir))]);
    let (files, warnings, source_name) = gather_all(&mut g);
    assert_eq!(
        paths_of(&files),
        vec![
            "Sejf Obsidiana/.obsidian/app.json",
            "Sejf Obsidiana/Notatki/Zażółć.md",
        ]
    );
    assert_eq!(source_name, "Sejf Obsidiana");
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("duży.bin"));
    let registry = builtin_registry();
    let detected = registry
        .detect_importer(&files, false)
        .expect("detect obsidian");
    assert_eq!(detected.id(), "obsidian");

    // Texts
    assert_eq!(FileGatherer::source_name_for(1, "Zażółć.md"), "Zażółć.md");
    assert_eq!(FileGatherer::source_name_for(1, ""), "");
    assert_eq!(FileGatherer::source_name_for(2, "a.md"), "2 file(s)");
    assert_eq!(FileGatherer::source_name_for(0, ""), "0 file(s)");
    let warn = FileGatherer::too_large_warning("duży.zip", 600 * 1024 * 1024, UiLocale::English);
    assert!(warn.starts_with("“duży.zip” (") && warn.contains("600"));

    // Limits (max_files, missing file, max_total_bytes)
    let many_dir = tmp.file_path("wiele");
    for i in 0..12 {
        write_raw(&format!("{many_dir}/n{i:02}.md"), &[b'a'; 100]);
    }
    let mut g2 = FileGatherer::new();
    g2.set_limits(GatherLimits {
        max_files: 10,
        max_file_bytes: 512 * 1024 * 1024,
        max_total_bytes: 550,
    });
    g2.start(vec![
        Url::new(&local_file_url(&many_dir)),
        Url::new(&local_file_url(&tmp.file_path("nie istnieje.zip"))),
    ]);
    let (files2, warnings2, source2) = gather_all(&mut g2);
    assert_eq!(files2.len(), 5);
    assert_eq!(warnings2.len(), 3);
    assert_eq!(source2, "2 file(s)");

    // Cancel partway through chunks
    let mut g3 = FileGatherer::new();
    g3.set_chunk_size(1);
    g3.start(vec![Url::new(&local_file_url(&many_dir))]);
    assert!(g3.step()); // listing
    assert!(g3.step()); // chunk 1
    let _ = g3.take_events();
    g3.cancel();
    assert!(!g3.running());
    assert!(
        g3.take_events()
            .iter()
            .any(|e| matches!(e, GatherEvent::Cancelled))
    );
}

#[test]
fn browser_pick_matches_gatherer() {
    struct PickCase<'a> {
        names: &'a [&'a str],
        sizes: &'a [usize],
        max_file: i64,
        max_total: i64,
        expected_read: usize,
        expected_warnings: usize,
    }

    let tmp = TempDir::new("browser-pick");
    let big = GatherLimits::default().max_file_bytes;
    let all = GatherLimits::default().max_total_bytes;
    let cases = [
        PickCase {
            names: &["Zażółć gęślą jaźń.md"],
            sizes: &[40],
            max_file: big,
            max_total: all,
            expected_read: 1,
            expected_warnings: 0,
        },
        PickCase {
            names: &["Przepisy.md", "Żurek.md", "pusty.md"],
            sizes: &[30, 20, 0],
            max_file: big,
            max_total: all,
            expected_read: 3,
            expected_warnings: 0,
        },
        PickCase {
            names: &["duży.zip", "mały.md"],
            sizes: &[3000, 6],
            max_file: 2000,
            max_total: all,
            expected_read: 1,
            expected_warnings: 1,
        },
        PickCase {
            names: &["a.md", "b.md", "ć.md", "d.md"],
            sizes: &[1000, 1000, 1000, 10],
            max_file: 2000,
            max_total: 2500,
            expected_read: 2,
            expected_warnings: 1,
        },
        PickCase {
            names: &["ą.md", "ogromny.zip", "ę.md", "ć.md", "ź.md"],
            sizes: &[1000, 2000, 1000, 1000, 10],
            max_file: 1500,
            max_total: 2500,
            expected_read: 2,
            expected_warnings: 2,
        },
        PickCase {
            names: &["a.md", "b.md"],
            sizes: &[1250, 1250],
            max_file: 2000,
            max_total: 2500,
            expected_read: 2,
            expected_warnings: 0,
        },
        PickCase {
            names: &["a.md", "b.md"],
            sizes: &[2000, 5],
            max_file: -1,
            max_total: 1000,
            expected_read: 0,
            expected_warnings: 1,
        },
        PickCase {
            names: &["a.zip", "b.zip"],
            sizes: &[20, 30],
            max_file: 10,
            max_total: all,
            expected_read: 0,
            expected_warnings: 2,
        },
    ];

    for (
        idx,
        PickCase {
            names,
            sizes,
            max_file,
            max_total,
            expected_read,
            expected_warnings,
        },
    ) in cases.into_iter().enumerate()
    {
        let limits = GatherLimits {
            max_files: GatherLimits::default().max_files,
            max_file_bytes: if max_file < 0 { i64::MAX } else { max_file },
            max_total_bytes: max_total,
        };
        let dir = tmp.file_path(&format!("wybór-{idx}"));
        let mut urls = Vec::new();
        let mut blobs = Vec::new();
        for (i, (&name, &size)) in names.iter().zip(sizes.iter()).enumerate() {
            let data = vec![b'a' + (i as u8); size];
            let p = format!("{dir}/{name}");
            write_raw(&p, &data);
            urls.push(Url::new(&local_file_url(&p)));
            blobs.push(data);
        }

        let mut g = FileGatherer::new();
        g.set_limits(limits);
        g.start(urls);
        let (gathered, gathered_warnings, gathered_name) = gather_all(&mut g);
        assert_eq!(gathered.len(), expected_read);
        assert_eq!(gathered_warnings.len(), expected_warnings);

        let mut collector = PickCollector::new(limits.max_file_bytes, limits.max_total_bytes);
        collector.closed(names.len());
        for (name, data) in names.iter().zip(blobs.iter()) {
            if let Some(slot) = collector.accept(data.len() as u64, name) {
                collector.ready_with(slot, data.clone());
            }
        }
        assert!(collector.finished());
        let picked = collector.take_result().unwrap();

        let ws = FakeWorkspace::new("Test");
        let mut c = ImportController::new();
        c.set_gather_limits(limits);
        c.set_picked_files(picked, Some(&ws));
        assert_eq!(c.input_file_count(), gathered.len());
        let gathered_bytes: i64 = gathered.iter().map(InputFile::size).sum();
        assert_eq!(c.input_bytes(), gathered_bytes);
        assert_eq!(c.read_warnings(), gathered_warnings.as_slice());
        assert_eq!(c.source_name(), gathered_name);

        // Empty pick changes nothing
        let prev_source = c.source_name().to_owned();
        c.set_picked_files(Vec::new(), Some(&ws));
        assert_eq!(c.source_name(), prev_source);
    }
}

#[cfg(unix)]
#[test]
fn gather_skips_symlinks_outside_chosen_folder() {
    use std::os::unix::fs::symlink;

    let tmp = TempDir::new("gather-symlinks");
    let secret = tmp.file_path("poza/klucz prywatny");
    write_raw(&secret, b"-----BEGIN OPENSSH PRIVATE KEY-----\n");
    let dir = tmp.file_path("Pobrany sejf");
    write_raw(&format!("{dir}/Notatki/Źródło.md"), "- treść\n".as_bytes());
    symlink(secret, format!("{dir}/Notatki/klucz.md")).unwrap();
    symlink(
        format!("{dir}/Notatki/Źródło.md"),
        format!("{dir}/Skrót.md"),
    )
    .unwrap();
    symlink(tmp.file_path("poza"), format!("{dir}/folder-poza")).unwrap();

    let mut g = FileGatherer::new();
    g.start(vec![Url::new(&local_file_url(&dir))]);
    let (files, warnings, _) = gather_all(&mut g);
    for f in &files {
        assert!(!String::from_utf8_lossy(&f.data).contains("PRIVATE KEY"));
    }
    assert_eq!(
        paths_of(&files),
        vec!["Pobrany sejf/Notatki/Źródło.md", "Pobrany sejf/Skrót.md"]
    );
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("klucz.md"));
}

#[test]
fn content_urls_and_document_provider_import() {
    let tree = Url::new(K_TREE);
    assert!(is_document_url(&tree));
    assert_eq!(file_system_path_of(&tree), K_TREE);
    assert_eq!(display_name_of(&tree), "Sejf");
    let download =
        Url::new("content://com.android.providers.downloads.documents/document/msf%3A1000012345");
    assert_eq!(display_name_of(&download), "1000012345");
    assert!(!is_document_url(&Url::new("file:///tmp/x.md")));
    assert_eq!(
        url_from_user_input("/home/łucja/Zażółć.md").to_local_file(),
        "/home/łucja/Zażółć.md"
    );
    assert_eq!(
        url_from_user_input("file:///tmp/Notatki").to_local_file(),
        "/tmp/Notatki"
    );
    assert!(is_document_url(&url_from_user_input(K_TREE)));
    assert!(url_from_user_input("   ").to_encoded().is_empty());

    // DocumentProvider tree walk
    let docs = obsidian_tree();
    let mut g = FileGatherer::new();
    g.set_document_provider(Some(Rc::clone(&docs) as Rc<dyn DocumentProvider>));
    g.start(vec![Url::new(K_TREE)]);
    let (files, warnings, source_name) = gather_all(&mut g);
    assert_eq!(
        paths_of(&files),
        vec![
            "Sejf/.obsidian/app.json",
            "Sejf/Notatki/Zażółć gęślą jaźń.md",
            "Sejf/Notatki/Łódź.md",
            "Sejf/zdjęcie.png",
        ]
    );
    assert_eq!(source_name, "Sejf");
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("Plan podróży"));
    assert_eq!(docs.listings.load(std::sync::atomic::Ordering::Relaxed), 3);
    assert_eq!(docs.reads.load(std::sync::atomic::Ordering::Relaxed), 4);

    // Import picked folder via ImportController + open_target navigation
    let mut ws = FakeWorkspace::new("Test");
    let mut c = ImportController::new();
    c.set_document_provider(Some(docs));
    c.add_folder(Url::new(K_TREE), Some(&ws));
    assert_eq!(c.state(), ImportState::Reading);
    c.gather_to_completion(Some(&ws));
    assert_eq!(c.state(), ImportState::Ready);
    assert_eq!(c.source_name(), "Sejf");
    assert_eq!(c.effective_id(), "obsidian");
    assert_eq!(c.preview().unwrap().pages, 2);
    assert_eq!(c.preview().unwrap().attachments, 1);
    assert!(!ws.exists("Import/Obsidian"));
    c.start_import(Some(&mut ws));
    c.write_to_completion(&mut ws);
    assert_eq!(c.state(), ImportState::Done);
    assert!(ws.exists("Import/Obsidian/Notatki/Zażółć gęślą jaźń.md"));
    assert!(ws.exists("Import/Obsidian/Notatki/Łódź.md"));
    let _ = c.take_events();
    c.open_target(Some(&ws));
    assert!(c.take_events().into_iter().any(|e| matches!(
        e,
        ImportEvent::Navigate { view, path } if view == "allPages" && path == "Import/Obsidian"
    )));

    // Multi-document + local deduplication + unknown-size oversized + unreadable
    let tmp = TempDir::new("gather-mixed");
    let local = tmp.file_path("lokalne/Notatka.md");
    write_raw(&local, b"- z komputera\n");
    let mut mixed = FakeDocumentProvider::default();
    let a = "content://com.android.providers.downloads.documents/document/msf%3A11";
    let b = "content://com.android.providers.downloads.documents/document/msf%3A12";
    let locked = "content://com.google.android.apps.docs.storage/document/acc%3D1%3Bdoc%3D7";
    let huge = "content://com.android.providers.downloads.documents/document/msf%3A13";
    mixed.add_file(a, "Notatka.md", b"- z telefonu\n".to_vec());
    mixed.add_file(b, "Zakupy.txt", b"mleko\n".to_vec());
    mixed.add_file(locked, "Tajne.md", b"x".to_vec());
    mixed
        .read_errors
        .insert(locked.to_owned(), "permission denied".to_owned());
    mixed.add_file_unknown_size(huge, "Wielki.md", vec![b'a'; 5000]);
    let mut gm = FileGatherer::new();
    gm.set_document_provider(Some(Rc::new(mixed)));
    gm.set_limits(GatherLimits {
        max_file_bytes: 4000,
        ..GatherLimits::default()
    });
    gm.start(vec![
        Url::new(a),
        Url::new(b),
        Url::new(locked),
        Url::new(huge),
        Url::new(&local_file_url(&local)),
    ]);
    let (mfiles, mwarns, msource) = gather_all(&mut gm);
    assert_eq!(
        paths_of(&mfiles),
        vec!["Notatka 2.md", "Notatka.md", "Zakupy.txt"]
    );
    assert_eq!(msource, "5 file(s)");
    assert_eq!(mwarns.len(), 2);
    let joined = mwarns.join("\n");
    assert!(joined.contains("Tajne.md") && joined.contains("Wielki.md"));
}

#[test]
fn preview_import_override_case_collision_and_cancel() {
    let mut ws = FakeWorkspace::new("Test");
    ws.put_text("journals/2026-10-14.md", "- moja notatka z rana\n");
    ws.put_text("Import/Logseq/Zakupy.md", "- już tu jestem\n");

    let mut c = ImportController::new();
    c.set_write_chunk(2);
    assert_eq!(c.state(), ImportState::Empty);
    c.set_input(logseq_graph(), "graf", Vec::new(), Some(&ws));
    assert_eq!(c.state(), ImportState::Ready);
    assert_eq!(c.detected_id(), "logseq");
    assert_eq!(c.effective_id(), "logseq");
    assert_eq!(c.effective_name(), "Logseq");
    assert_eq!(c.target_folder(), "Import/Logseq");

    let p = c.preview().unwrap();
    assert_eq!(p.pages, 2);
    assert_eq!(p.journals, 1);
    assert_eq!(p.journals_appended, 1);
    assert_eq!(p.attachments, 1);
    assert_eq!(p.file_count, 4);
    assert!(p.folder_exists);
    assert_eq!(p.renamed, 1);
    assert!(
        p.files
            .iter()
            .any(|f| f.path == "Import/Logseq/Zakupy 2.md")
    );
    // Preview wrote nothing
    assert_eq!(
        ws.read_text("journals/2026-10-14.md").as_deref(),
        Some("- moja notatka z rana\n")
    );
    assert!(!ws.exists("Import/Logseq/Pomysły.md"));

    c.start_import(Some(&mut ws));
    c.write_to_completion(&mut ws);
    assert_eq!(c.state(), ImportState::Done);
    let r = c.report().unwrap();
    assert_eq!(r.pages, 2);
    assert_eq!(r.journals, 1);
    assert_eq!(r.appended, 1);
    assert_eq!(r.attachments, 1);
    assert_eq!(r.written, 4);
    assert!(r.failed.is_empty());
    assert!(!r.cancelled);
    assert!(ws.read_text("journals/2026-10-14.md").unwrap().starts_with(
        "- moja notatka z rana\n\n## Import (Logseq)\n\n- Spotkanie z Łucją o źródłach\n"
    ));
    assert_eq!(
        ws.read_text("Import/Logseq/Zakupy.md").as_deref(),
        Some("- już tu jestem\n")
    );
    assert!(ws.exists("Import/Logseq/Zakupy 2.md"));
    assert!(
        ws.read_text("Import/Logseq/Pomysły.md")
            .unwrap()
            .contains("Zakupy 2")
    );
    assert!(ws.exists("assets/Logseq/paragon.png"));

    // Importer override + custom target folder + invalid folder blocking
    let mut ws2 = FakeWorkspace::new("Test2");
    let mut c2 = ImportController::new();
    c2.set_input(
        vec![
            text_file("Notatka o źdźbłach.md", "Treść [[Inna]]\n"),
            text_file("Inna.md", "x\n"),
        ],
        "2 pliki",
        Vec::new(),
        Some(&ws2),
    );
    assert_eq!(c2.detected_id(), "markdown");
    assert_eq!(c2.target_folder(), "Import/Markdown");
    c2.set_importer_id("obsidian", Some(&ws2));
    assert_eq!(c2.effective_id(), "obsidian");
    assert_eq!(c2.target_folder(), "Import/Obsidian");
    c2.set_target_folder("Archiwum/Stare", Some(&ws2));
    assert!(c2.target_folder_error().is_empty());
    c2.set_importer_id("markdown", Some(&ws2));
    assert_eq!(c2.target_folder(), "Archiwum/Stare");
    c2.set_target_folder("../poza", Some(&ws2));
    assert!(!c2.target_folder_error().is_empty());
    c2.start_import(Some(&mut ws2));
    assert_ne!(c2.state(), ImportState::Importing);
    c2.set_target_folder("Archiwum/Stare", Some(&ws2));
    c2.start_import(Some(&mut ws2));
    c2.write_to_completion(&mut ws2);
    assert!(ws2.exists("Archiwum/Stare/Notatka o źdźbłach.md"));

    // Unrecognised, empty, no workspace, clear
    let mut c3 = ImportController::new();
    c3.set_input(
        vec![InputFile::new("dane.bin", vec![0, 1, 2])],
        "dane.bin",
        Vec::new(),
        Some(&ws2),
    );
    assert_eq!(c3.state(), ImportState::Error);
    assert!(c3.detected_id().is_empty());
    c3.set_input(
        vec![text_file("notes.json", "{\"activeNotes\": []}")],
        "notes.json",
        Vec::new(),
        Some(&ws2),
    );
    assert_eq!(c3.state(), ImportState::Error);
    assert_eq!(c3.detected_id(), "simplenote");
    c3.clear();
    assert_eq!(c3.state(), ImportState::Empty);
    assert_eq!(c3.input_file_count(), 0);
    c3.set_input(vec![text_file("a.md", "x")], "a.md", Vec::new(), None);
    assert_eq!(c3.state(), ImportState::Error);

    // Chunked write cancel + closing vault clears
    let mut ws4 = FakeWorkspace::new("Cancel");
    let mut c4 = ImportController::new();
    c4.set_write_chunk(1);
    let many: Vec<InputFile> = (0..10)
        .map(|i| {
            text_file(
                &format!("notatki/Strona {i}.md"),
                &format!("- treść {i} ąę\n"),
            )
        })
        .collect();
    c4.set_input(many, "notatki", Vec::new(), Some(&ws4));
    c4.start_import(Some(&mut ws4));
    assert_eq!(c4.state(), ImportState::Importing);
    c4.cancel();
    c4.write_to_completion(&mut ws4);
    assert_eq!(c4.state(), ImportState::Done);
    let rep = c4.report().unwrap();
    assert!(rep.cancelled);
    assert!((1..10).contains(&rep.written));

    c4.set_input(logseq_graph(), "graf", Vec::new(), Some(&ws4));
    assert_eq!(c4.state(), ImportState::Ready);
    c4.on_workspace_closed();
    assert_eq!(c4.state(), ImportState::Empty);
    assert_eq!(c4.input_file_count(), 0);
}

#[test]
fn large_zip_staged_on_disk_and_cleaned_up() {
    let tmp = TempDir::new("large-zip");
    let cache = tmp.file_path("cache");
    fs::create_dir_all(&cache).unwrap();

    let mut ws = FakeWorkspace::new("Staging");
    ws.cache_dir = cache.clone();

    let payload_size = (DISK_ARCHIVE_BYTES as usize) + 64 * 1024;
    let recording: Vec<u8> = (0..payload_size)
        .map(|i| ((i.wrapping_mul(131).wrapping_add(17)) & 0xff) as u8)
        .collect();
    let mut entries: Vec<FileEntry> = logseq_graph()
        .into_iter()
        .map(|f| FileEntry::new(f.path, f.data))
        .collect();
    entries.push(FileEntry::new(
        "graf/assets/nagranie.m4a",
        recording.clone(),
    ));
    entries[2] = FileEntry::new(
        "graf/pages/Zakupy.md",
        b"- mleko ![](../assets/paragon.png)\n- ![](../assets/nagranie.m4a)\n".to_vec(),
    );
    let zip = write_zip(
        &entries,
        &ZipWriteOptions {
            store_compressed_formats: true,
            ..ZipWriteOptions::default()
        },
    );
    assert!(zip.len() as i64 > DISK_ARCHIVE_BYTES);

    let local_zip = tmp.file_path("Logseq — duży eksport.zip");
    write_raw(&local_zip, &zip);

    let mut c = ImportController::new();
    c.add_urls(vec![Url::new(&local_file_url(&local_zip))], Some(&ws));
    c.gather_to_completion(Some(&ws));
    assert_eq!(c.state(), ImportState::Ready);
    assert_eq!(c.effective_id(), "logseq");
    assert_eq!(c.preview().unwrap().attachments, 2);

    c.start_import(Some(&mut ws));
    c.write_to_completion(&mut ws);
    assert_eq!(c.state(), ImportState::Done);
    assert_eq!(
        ws.read_binary("assets/Logseq/nagranie.m4a").unwrap(),
        recording
    );
    assert!(ws.exists("Import/Logseq/Zakupy.md"));
    c.clear();
    let remaining: Vec<_> = fs::read_dir(cache)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().starts_with("import-"))
        .collect();
    assert!(remaining.is_empty());
}

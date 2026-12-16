//! The folder publisher's path safety: a symbolic link below the target folder (to a folder or a
//! file — a Syncthing folder syncs links as links on Unix) is never written, replaced or deleted
//! through, so nothing outside the folder changes, and every refused file is in the report.

#![cfg(unix)]

mod common;

use std::cell::Cell;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::rc::Rc;

use brulion_publish::{
    ItemKind, PublishCredentials, PublishManifest, PublishReport, PublishTarget, Publisher,
    TargetKind,
};

use common::{EventLoop, Notebook, TempDir, fixed_clock, run_publisher, scope_of, write_blog};

fn make_notebook() -> Notebook {
    let mut nb = Notebook::new();
    write_blog(&mut nb);
    nb.write("Blog/Archiwum/Stary wpis.md", "Zażółć gęślą jaźń.\n");
    nb
}

fn folder_target(path: &str) -> PublishTarget {
    PublishTarget {
        id: "t0000000000f1".to_owned(),
        name: "Mój folder".to_owned(),
        kind: TargetKind::Folder,
        path: path.to_owned(),
        scope: scope_of(&[(ItemKind::Folder, "Blog")]),
        ..PublishTarget::default()
    }
}

fn publish(
    publisher: &Publisher,
    event_loop: &Rc<EventLoop>,
    nb: &Notebook,
    t: &PublishTarget,
    m: &PublishManifest,
    force: bool,
) -> PublishReport {
    let site = nb.site(t);
    let c = PublishCredentials::default();
    run_publisher(event_loop, |done| {
        publisher.publish(t, &site, m, &c, force, done);
    })
}

fn new_publisher(event_loop: &Rc<EventLoop>) -> Publisher {
    Publisher::new(None, event_loop.post(), fixed_clock(2026, 11, 20, 18, 30))
}

/// Every entry below `dir`, by its path from there (empty: nothing was made there).
fn entries(dir: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        let Ok(list) = fs::read_dir(dir) else {
            return;
        };
        for e in list.flatten() {
            let path = e.path();
            out.push(
                path.strip_prefix(root)
                    .expect("below root")
                    .to_string_lossy()
                    .into_owned(),
            );
            if e.file_type().is_ok_and(|k| k.is_dir()) {
                walk(root, &path, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

fn failed_paths(r: &PublishReport) -> Vec<&str> {
    let mut paths: Vec<&str> = r.failures.iter().map(|f| f.path.as_str()).collect();
    paths.sort_unstable();
    paths
}

fn is_link(path: &str) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

#[test]
fn symlinked_folder_below_the_root_is_never_written_through() {
    let tmp = TempDir::new("folder-link-assets");
    let outside = tmp.file_path("outside");
    fs::create_dir_all(&outside).expect("outside");
    let root = tmp.file_path("strona");
    fs::create_dir_all(&root).expect("root");
    symlink(&outside, format!("{root}/assets")).expect("assets -> outside");

    let event_loop = EventLoop::new();
    let publisher = new_publisher(&event_loop);
    let nb = make_notebook();
    let t = folder_target(&root);
    let r = publish(
        &publisher,
        &event_loop,
        &nb,
        &t,
        &PublishManifest::default(),
        false,
    );

    assert_eq!(
        entries(Path::new(&outside)),
        Vec::<String>::new(),
        "written outside the publish folder"
    );
    assert!(is_link(&format!("{root}/assets")));
    assert!(!r.ok);
    assert_eq!(r.error_code, "files-failed");
    assert_eq!(failed_paths(&r), ["assets/kot.png"]);
    assert_eq!(r.failures[0].code, "io");
    assert!(
        r.failures[0].message.contains("symbolic link"),
        "{}",
        r.failures[0].message
    );
    // The rest went, and the manifest holds only what was written.
    assert!(Path::new(&format!("{root}/index.html")).exists());
    assert!(Path::new(&format!("{root}/Blog/Archiwum/Stary wpis.html")).exists());
    assert!(r.manifest_changed);
    assert!(r.manifest.files.contains_key("index.html"));
    assert!(!r.manifest.files.contains_key("assets/kot.png"));
    assert_eq!(r.uploaded, nb.site(&t).files.len() - 1);
}

#[test]
fn nested_symlinked_folder_is_never_written_through() {
    let tmp = TempDir::new("folder-link-nested");
    let outside = tmp.file_path("outside");
    fs::create_dir_all(&outside).expect("outside");
    let root = tmp.file_path("strona");
    fs::create_dir_all(format!("{root}/Blog")).expect("root/Blog");
    symlink(&outside, format!("{root}/Blog/Archiwum")).expect("Blog/Archiwum -> outside");

    let event_loop = EventLoop::new();
    let publisher = new_publisher(&event_loop);
    let nb = make_notebook();
    let t = folder_target(&root);
    let r = publish(
        &publisher,
        &event_loop,
        &nb,
        &t,
        &PublishManifest::default(),
        false,
    );

    assert_eq!(entries(Path::new(&outside)), Vec::<String>::new());
    assert!(!r.ok);
    assert_eq!(failed_paths(&r), ["Blog/Archiwum/Stary wpis.html"]);
    assert!(Path::new(&format!("{root}/Blog/Pierwszy wpis.html")).exists());
    assert!(
        !r.manifest
            .files
            .contains_key("Blog/Archiwum/Stary wpis.html")
    );
}

#[test]
fn symlinked_folder_is_not_made_into_below_the_link() {
    // `Blog -> outside`: Blog/Archiwum is not there yet, so creating it would make
    // outside/Archiwum.
    let tmp = TempDir::new("folder-link-mkdir");
    let outside = tmp.file_path("outside");
    fs::create_dir_all(&outside).expect("outside");
    let root = tmp.file_path("strona");
    fs::create_dir_all(&root).expect("root");
    symlink(&outside, format!("{root}/Blog")).expect("Blog -> outside");

    let event_loop = EventLoop::new();
    let publisher = new_publisher(&event_loop);
    let nb = make_notebook();
    let t = folder_target(&root);
    let r = publish(
        &publisher,
        &event_loop,
        &nb,
        &t,
        &PublishManifest::default(),
        false,
    );

    assert_eq!(entries(Path::new(&outside)), Vec::<String>::new());
    assert!(!r.ok);
    assert_eq!(
        failed_paths(&r),
        [
            "Blog/Archiwum/Stary wpis.html",
            "Blog/Drugi wpis.html",
            "Blog/Pierwszy wpis.html",
        ]
    );
    for f in &r.failures {
        assert!(!r.manifest.files.contains_key(&f.path), "{}", f.path);
    }
}

#[test]
fn symlinked_file_at_the_destination_is_not_replaced() {
    let tmp = TempDir::new("folder-link-file");
    let outside = tmp.file_path("outside");
    fs::create_dir_all(&outside).expect("outside");
    fs::write(format!("{outside}/style.css"), "body{color:red}").expect("outside style");
    let root = tmp.file_path("strona");
    fs::create_dir_all(&root).expect("root");
    symlink(format!("{outside}/style.css"), format!("{root}/style.css"))
        .expect("style.css -> outside");

    let event_loop = EventLoop::new();
    let publisher = new_publisher(&event_loop);
    let nb = make_notebook();
    let t = folder_target(&root);

    // Unknown content there: a conflict, nothing written.
    let r = publish(
        &publisher,
        &event_loop,
        &nb,
        &t,
        &PublishManifest::default(),
        false,
    );
    assert_eq!(r.error_code, "conflicts");
    assert!(r.conflicts.iter().any(|p| p.path == "style.css"));

    // "Replace them": the link is still not written through or replaced.
    let r = publish(
        &publisher,
        &event_loop,
        &nb,
        &t,
        &PublishManifest::default(),
        true,
    );
    assert_eq!(
        fs::read_to_string(format!("{outside}/style.css")).expect("outside style"),
        "body{color:red}"
    );
    assert!(is_link(&format!("{root}/style.css")));
    assert!(!r.ok);
    assert_eq!(failed_paths(&r), ["style.css"]);
    assert!(!r.manifest.files.contains_key("style.css"));
    assert!(r.manifest.files.contains_key("index.html"));
}

#[test]
fn deletion_never_goes_through_a_symlinked_folder() {
    let tmp = TempDir::new("folder-link-delete");
    let root = tmp.file_path("strona");
    let event_loop = EventLoop::new();
    let publisher = new_publisher(&event_loop);
    let mut nb = make_notebook();
    let t = folder_target(&root);
    let r = publish(
        &publisher,
        &event_loop,
        &nb,
        &t,
        &PublishManifest::default(),
        false,
    );
    assert!(r.ok, "{} {}", r.error_code, r.error);
    let manifest = r.manifest;
    let old = "Blog/Archiwum/Stary wpis.html";
    let published = fs::read(format!("{root}/{old}")).expect("published");

    // Outside: the same file name and content (so a delete through the link would take it).
    let outside = tmp.file_path("outside");
    fs::create_dir_all(&outside).expect("outside");
    fs::write(format!("{outside}/Stary wpis.html"), &published).expect("outside copy");

    // Between the listing and the deletion the folder becomes a link to outside (Syncthing
    // bringing a link in).
    nb.remove("Blog/Archiwum/Stary wpis.md");
    let swapped = Rc::new(Cell::new(false));
    {
        let swapped = Rc::clone(&swapped);
        let root = root.clone();
        let outside = outside.clone();
        let aside = tmp.file_path("aside");
        publisher.on_progress(move |phase, _, _| {
            if phase == "deleting" && !swapped.replace(true) {
                fs::rename(format!("{root}/Blog/Archiwum"), &aside).expect("move aside");
                symlink(&outside, format!("{root}/Blog/Archiwum")).expect("link");
            }
        });
    }
    let r = publish(&publisher, &event_loop, &nb, &t, &manifest, false);

    assert!(swapped.get());
    assert!(
        Path::new(&format!("{outside}/Stary wpis.html")).exists(),
        "deleted outside the publish folder"
    );
    assert!(Path::new(&outside).is_dir());
    assert!(is_link(&format!("{root}/Blog/Archiwum")));
    assert!(!r.ok);
    assert_eq!(failed_paths(&r), [old]);
    assert!(r.failures[0].message.contains("symbolic link"));
    assert_eq!(r.deleted, 0);
    // Not deleted: still recorded.
    assert!(r.manifest.files.contains_key(old));
}

#[test]
fn symlinked_target_folder_itself_is_fine() {
    // The folder the user chose may be a link (e.g. ~/www -> /srv/www): only links below it are
    // refused.
    let tmp = TempDir::new("folder-link-root");
    let real = tmp.file_path("prawdziwy");
    fs::create_dir_all(&real).expect("real");
    let root = tmp.file_path("strona");
    symlink(&real, &root).expect("root -> real");

    let event_loop = EventLoop::new();
    let publisher = new_publisher(&event_loop);
    let mut nb = make_notebook();
    let t = folder_target(&root);
    let r = publish(
        &publisher,
        &event_loop,
        &nb,
        &t,
        &PublishManifest::default(),
        false,
    );
    assert!(r.ok, "{} {} {:?}", r.error_code, r.error, r.failures);
    assert!(Path::new(&format!("{real}/Blog/Archiwum/Stary wpis.html")).exists());

    nb.remove("Blog/Archiwum/Stary wpis.md");
    let r = publish(&publisher, &event_loop, &nb, &t, &r.manifest, false);
    assert!(r.ok, "{} {} {:?}", r.error_code, r.error, r.failures);
    assert_eq!(r.deleted, 1);
    assert!(!Path::new(&format!("{real}/Blog/Archiwum")).exists());
    assert!(Path::new(&format!("{real}/Blog/Pierwszy wpis.html")).exists());
}

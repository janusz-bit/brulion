//! `tst_backup_archive`: the streamed ZIP — every byte comes back exactly, a run on a thread and
//! one in slices give the same files, files changing under the writer never tear an entry, a
//! failed or cancelled run leaves nothing behind, and malformed or hostile archives are refused.

#[macro_use]
mod common;

use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, OnceLock};

use brulion_backup::{
    ArchiveEntry, ArchiveInfo, ArchiveLimits, ArchiveProblem, ArchiveReader, BackupWriter,
    EntryPath, Step, Task, WriteError, WriteOptions, check_entry_path, collect_sources, file_crc32,
    read_backup_manifest,
};
use brulion_backup::{SourceFile, Sources};
use common::{
    TempDir, names_in, open_vault, raw_zip, read_file, run_task, run_writer, with_manifest,
    write_file,
};
use flate2::Crc;

const ZIP_NAME: &str = "Brulion-N-2026-11-02-143005.zip";

/// A repeatable pseudo-random byte stream (xorshift).
fn random_bytes(size: usize, seed: u32) -> Vec<u8> {
    let mut x = seed.wrapping_mul(2_654_435_761).max(1);
    (0..size)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 8) as u8
        })
        .collect()
}

/// The notes of the round trip: BOM, CRLF, stray CR, binary, empty, Polish names, deep folders.
fn sample_files() -> Vec<(String, Vec<u8>)> {
    let binary: Vec<u8> = (0..70_000usize)
        .map(|i| ((i * 7 + i / 251) & 0xff) as u8)
        .collect();
    let random = random_bytes(300_000, 42);
    let mut files: Vec<(String, Vec<u8>)> = vec![
        (
            "Żółw ąćęłńóśźż.md".into(),
            "- zażółć gęślą jaźń\n".as_bytes().to_vec(),
        ),
        ("BOM.md".into(), b"\xEF\xBB\xBF- z BOM\n".to_vec()),
        ("Windows.md".into(), b"- a\r\n- b\r\n".to_vec()),
        ("Mieszane.md".into(), b"- a\r- b\n- c\r\n\n\n".to_vec()),
        ("Pusty.md".into(), Vec::new()),
        ("Bez końca wiersza.md".into(), b"x".to_vec()),
        ("Dwa.md".into(), b"ab".to_vec()),
        (
            "Folder/Głębiej/jeszcze głębiej/notatka.md".into(),
            "- głęboko\n".as_bytes().to_vec(),
        ),
        ("assets/obrazek.png".into(), binary),
        ("assets/losowe.bin".into(), random.clone()),
        (
            "assets/film z dźwiękiem.mp4".into(),
            random[..10_000].to_vec(),
        ),
        (
            ".brulion/config.json".into(),
            b"{\"journalsFolder\": \"dziennik\"}\n".to_vec(),
        ),
        (
            ".brulion/dictionary.txt".into(),
            "gęślą\nzażółć\nŹdźbło\n".as_bytes().to_vec(),
        ),
        (
            ".brulion/comments/20261129-101200-ania-k3f9.md".into(),
            "---\nnote: Żółw.md\nauthor: Ania\n---\nZażółć gęślą jaźń?\r\n"
                .as_bytes()
                .to_vec(),
        ),
    ];
    if cfg!(target_os = "linux") {
        // A notebook synced from Linux or Android may have it.
        files.push((
            "Spotkanie 10:30.md".into(),
            "- dwukropek w środku nazwy\n".as_bytes().to_vec(),
        ));
    }
    files
}

fn entry_names(zip_path: &str) -> Vec<String> {
    let mut reader = ArchiveReader::new(zip_path);
    let info = reader.read_entries(&ArchiveLimits::default());
    let mut out: Vec<String> = info
        .entries
        .iter()
        .map(|e| format!("{}{}", e.path, if e.folder { "/" } else { "" }))
        .collect();
    out.sort();
    out
}

fn options_for(target: &str) -> WriteOptions {
    WriteOptions {
        target_path: target.to_owned(),
        ..WriteOptions::default()
    }
}

/// A sink that keeps nothing: the size of every write it was given, so that a test can tell an
/// entry inflated in pieces from one held whole.
#[derive(Default)]
struct CountingDevice {
    total: i64,
    largest: i64,
    writes: i64,
    crc: Crc,
    /// A full disk: writes fail once this many bytes came (negative: never).
    refuse_after: Option<i64>,
}

impl Write for CountingDevice {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        let n = data.len() as i64;
        if self
            .refuse_after
            .is_some_and(|limit| self.total + n > limit)
        {
            return Err(std::io::Error::other("a full disk"));
        }
        self.total += n;
        self.largest = self.largest.max(n);
        self.writes += 1;
        self.crc.update(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn read_entries(reader: &mut ArchiveReader) -> ArchiveInfo {
    reader.read_entries(&ArchiveLimits::default())
}

fn sources_of(root: &str) -> Sources {
    let mut vault = open_vault(root, "");
    collect_sources(&mut vault)
}

fn hook(f: impl Fn(&str, i64) + Send + Sync + 'static) -> Option<brulion_backup::OnRead> {
    Some(Arc::new(f))
}

#[test]
fn round_trip_is_byte_exact() {
    for threads in [true, false] {
        let dir = TempDir::new();
        let root = dir.file("Notatnik");
        let files = sample_files();
        for (path, bytes) in &files {
            write_file(&format!("{root}/{path}"), bytes);
        }
        std::fs::create_dir_all(format!("{root}/Pusty folder/w środku")).expect("folders");
        write_file(&format!("{root}/.trash/usunięty.md"), b"nie");
        write_file(&format!("{root}/.git/HEAD"), b"nie");

        let mut vault = open_vault(&root, "");
        let sources = collect_sources(&mut vault);
        let options = WriteOptions {
            target_path: dir.file("kopie/Brulion-Notatnik-2026-11-02-143005.zip"),
            notebook_id: vault.id().to_owned(),
            create_folder: true,
            ..WriteOptions::default()
        };
        let result = run_writer(threads, sources, options.clone());
        assert!(result.ok(), "{threads}: {}", result.detail);
        assert_eq!(result.path, options.target_path);
        assert_eq!(
            result.bytes,
            std::fs::metadata(&options.target_path)
                .expect("the backup")
                .len() as i64
        );
        assert_eq!(result.files as usize, files.len());
        assert!(result.skipped.is_empty());
        assert!(result.complete());
        assert_eq!(names_in(&dir.file("kopie")).len(), 1);
        let manifest = read_backup_manifest(&options.target_path);
        assert!(manifest.valid);
        assert!(manifest.complete);
        assert_eq!(manifest.notebook_id, options.notebook_id);

        let mut reader = ArchiveReader::new(&options.target_path);
        let info = read_entries(&mut reader);
        assert!(info.ok(), "{}", info.detail);
        assert_eq!(info.entries.len(), files.len() + 1);
        let by_path: HashMap<&str, &ArchiveEntry> =
            info.entries.iter().map(|e| (e.path.as_str(), e)).collect();
        assert!(by_path["Pusty folder/w środku"].folder);
        assert!(!by_path.contains_key(".trash/usunięty.md"));
        assert!(!by_path.contains_key(".git/HEAD"));
        for (path, bytes) in &files {
            let entry = by_path
                .get(path.as_str())
                .unwrap_or_else(|| panic!("{path}"));
            assert!(reader.verify(entry, None), "{path}");
            assert_eq!(
                reader.read(entry).as_deref(),
                Some(bytes.as_slice()),
                "{path}"
            );
            assert_eq!(
                file_crc32(&format!("{root}/{path}"), None),
                Some(entry.crc32),
                "{path}"
            );
        }
        // Text is deflated, a film is stored as it is.
        let png = by_path["assets/obrazek.png"];
        assert_eq!(png.compressed_size, png.size);
        assert_eq!(
            by_path["assets/film z dźwiękiem.mp4"].compressed_size,
            10_000
        );
    }
}

#[test]
fn a_large_file_is_streamed() {
    for threads in [true, false] {
        let dir = TempDir::new();
        let root = dir.file("N");
        let mut chunk = vec![b'a'; 1 << 20];
        std::fs::create_dir_all(&root).expect("the notebook");
        {
            let mut file = std::fs::File::create(format!("{root}/duży.txt")).expect("a file");
            for i in 0..12u8 {
                chunk[0] = i;
                file.write_all(&chunk).expect("written");
            }
        }
        let sources = sources_of(&root);
        let reads = Arc::new(AtomicI64::new(0));
        let counted = reads.clone();
        let options = WriteOptions {
            target_path: dir.file(ZIP_NAME),
            on_read: hook(move |_, _| {
                counted.fetch_add(1, Ordering::SeqCst);
            }),
            ..WriteOptions::default()
        };
        let result = run_writer(threads, sources, options.clone());
        assert!(result.ok(), "{}", result.detail);
        assert!(
            reads.load(Ordering::SeqCst) > 100,
            "read in many small pieces, never whole"
        );
        let mut reader = ArchiveReader::new(&options.target_path);
        let info = read_entries(&mut reader);
        assert_eq!(info.entries.len(), 1);
        assert_eq!(info.entries[0].size, 12 << 20);
        assert!(reader.verify(&info.entries[0], None));
        // Deflated whatever the mode: in slices the compression goes on between turns of the host.
        assert!(info.entries[0].compressed_size < info.entries[0].size / 10);
    }
}

#[test]
fn a_large_file_is_deflated_in_slices_the_host_stays_responsive() {
    // The browser has no threads: a file of several megabytes is deflated a piece at a time, and
    // the host runs between the pieces.
    let dir = TempDir::new();
    let root = dir.file("N");
    let words: [&[u8]; 8] = [
        "zażółć".as_bytes(),
        " gęślą ".as_bytes(),
        "jaźń\n".as_bytes(),
        b"- ",
        b"dom ",
        "łódź ".as_bytes(),
        "Ćma ".as_bytes(),
        b"[[Notatka]] ",
    ];
    let mut noise = vec![0u8; 8 << 20]; // text-like but not trivial: words in a random order
    let mut x = 7u32.wrapping_mul(2_654_435_761);
    let mut at = 0;
    while at < noise.len() {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        let word = words[(x >> 8) as usize % words.len()];
        let n = word.len().min(noise.len() - at);
        noise[at..at + n].copy_from_slice(&word[..n]);
        at += n;
    }
    write_file(&format!("{root}/duża notatka.md"), &noise);
    let sources = sources_of(&root);
    let options = options_for(&dir.file(ZIP_NAME));
    let mut writer = BackupWriter::new(sources, options.clone());
    let mut turns = 0;
    while !writer.step(1) {
        turns += 1;
    }
    assert!(turns >= 20, "{turns}");
    let result = writer.into_result();
    assert!(result.ok(), "{}", result.detail);
    let mut reader = ArchiveReader::new(&options.target_path);
    let info = read_entries(&mut reader);
    assert_eq!(info.entries.len(), 1);
    assert!(info.entries[0].compressed_size < info.entries[0].size / 2);
    assert_eq!(reader.read(&info.entries[0]), Some(noise));
}

#[test]
fn an_entry_is_inflated_into_a_device_in_pieces() {
    // No write is ever the whole entry: a restore of a file of any size needs a piece of memory.
    for stored in [false, true] {
        let size = 9usize << 20;
        let bytes: Vec<u8> = if stored {
            random_bytes(size, 11)
        } else {
            (0..size).map(|i| b'a' + ((i / 7) % 20) as u8).collect()
        };
        let dir = TempDir::new();
        let path = dir.file("z.zip");
        write_file(
            &path,
            &raw_zip(
                zip_entries![
                    ("Duży żółw.bin".as_bytes(), &bytes),
                    ("mały.md".as_bytes(), b"ok")
                ],
                if stored { 0 } else { 6 },
            ),
        );
        let mut reader = ArchiveReader::new(&path);
        let info = read_entries(&mut reader);
        assert!(info.ok(), "{}", info.detail);
        let entry = info.entries[0].clone();
        assert_eq!(entry.size, size as i64);

        let mut sink = CountingDevice::default();
        assert!(reader.extract_to(&entry, &mut sink, None), "{stored}");
        assert_eq!(sink.total, size as i64);
        assert_eq!(sink.crc.sum(), entry.crc32);
        assert!(sink.largest <= 256 << 10, "{}", sink.largest);
        assert!(sink.writes >= size as i64 / (256 << 10));

        // A sink that refuses (a full disk), and one stopped halfway.
        let mut full = CountingDevice {
            refuse_after: Some(1 << 20),
            ..CountingDevice::default()
        };
        assert!(!reader.extract_to(&entry, &mut full, None));
        let cancel = AtomicBool::new(false);
        let mut stopped = CountingDevice::default();
        // (Not cancelled yet.)
        assert!(reader.extract_to(&entry, &mut stopped, Some(&cancel)));
        cancel.store(true, Ordering::SeqCst);
        let mut never = CountingDevice::default();
        assert!(!reader.extract_to(&entry, &mut never, Some(&cancel)));
        assert_eq!(never.total, 0);
        // A folder is no file.
        let folder = ArchiveEntry {
            folder: true,
            ..entry
        };
        assert!(!reader.extract_to(&folder, &mut never, None));
    }
}

#[test]
fn an_entry_is_inflated_in_steps_that_can_stop_anywhere() {
    // The browser's restore: a step ends at its budget and the host runs; a budget of nothing
    // ends it after every piece, so the pieces can be counted.
    let size = 6usize << 20;
    let bytes: Vec<u8> = (0..size).map(|i| b'a' + ((i / 5) % 23) as u8).collect();
    let dir = TempDir::new();
    let path = dir.file("z.zip");
    write_file(
        &path,
        &raw_zip(zip_entries![(b"Duzy.bin", &bytes), (b"pusty.md", b"")], 6),
    );
    let mut reader = ArchiveReader::new(&path);
    let info = read_entries(&mut reader);
    assert!(info.ok());

    let mut sink = CountingDevice::default();
    let mut extraction = reader
        .begin_extract(&info.entries[0])
        .expect("an extraction");
    let mut steps = 0;
    let mut step;
    loop {
        step = extraction.step(Some(&mut sink), 0, None);
        if step != Step::More {
            break;
        }
        steps += 1;
    }
    assert_eq!(step, Step::Done);
    assert!(steps >= size / (64 << 10) - 2, "{steps}");
    assert_eq!(sink.total, size as i64);
    assert_eq!(sink.crc.sum(), info.entries[0].crc32);
    assert!(sink.largest <= 64 << 10);
    // Asked again: still done.
    assert_eq!(extraction.step(Some(&mut sink), 0, None), Step::Done);

    // Nothing kept: a checksum run. An empty entry is done at once. A cancel fails it.
    let mut extraction = reader
        .begin_extract(&info.entries[0])
        .expect("an extraction");
    loop {
        step = extraction.step(None, 1000, None);
        if step != Step::More {
            break;
        }
    }
    assert_eq!(step, Step::Done);
    let mut empty = reader
        .begin_extract(&info.entries[1])
        .expect("an extraction");
    assert_eq!(empty.step(None, 10, None), Step::Done);
    let cancel = AtomicBool::new(true);
    let mut cancelled = reader
        .begin_extract(&info.entries[0])
        .expect("an extraction");
    assert_eq!(cancelled.step(None, 10, Some(&cancel)), Step::Failed);
    // An extraction dropped halfway frees what it holds.
    let mut halfway = reader
        .begin_extract(&info.entries[0])
        .expect("an extraction");
    assert_eq!(halfway.step(None, 0, None), Step::More);
    drop(halfway);
    // A damaged entry fails at its end.
    let mut zip = raw_zip(zip_entries![(b"a.bin", &vec![b'x'; 3 << 20])], 0);
    let at = zip
        .windows(1000)
        .position(|w| w.iter().all(|&b| b == b'x'))
        .expect("the stored bytes");
    zip[at + (2 << 20)] = b'y';
    let bad = dir.file("bad.zip");
    write_file(&bad, &zip);
    let mut damaged = ArchiveReader::new(&bad);
    let bad_info = read_entries(&mut damaged);
    assert!(bad_info.ok());
    let mut extraction = damaged
        .begin_extract(&bad_info.entries[0])
        .expect("an extraction");
    loop {
        step = extraction.step(None, 1000, None);
        if step != Step::More {
            break;
        }
    }
    assert_eq!(step, Step::Failed);
}

#[test]
fn a_damaged_entry_is_refused_after_its_pieces_went_out() {
    let dir = TempDir::new();
    let mut zip = raw_zip(zip_entries![(b"a.bin", &vec![b'x'; 3 << 20])], 0);
    let at = zip
        .windows(1000)
        .position(|w| w.iter().all(|&b| b == b'x'))
        .expect("the stored bytes");
    zip[at + (2 << 20)] = b'y';
    let path = dir.file("z.zip");
    write_file(&path, &zip);
    let mut reader = ArchiveReader::new(&path);
    let info = read_entries(&mut reader);
    assert!(info.ok());
    let mut sink = CountingDevice::default();
    // The caller drops what came.
    assert!(!reader.extract_to(&info.entries[0], &mut sink, None));
}

#[test]
fn a_file_changing_during_the_run_is_read_again() {
    let big = vec![b'x'; 300_000];
    let mut grown = big.clone();
    grown.extend_from_slice(b"dopisane");
    let rows: [(&str, Vec<u8>); 4] = [
        ("it grows", grown),
        ("it shrinks", b"krotki".to_vec()),
        ("same size, other bytes", vec![b'y'; 300_000]),
        ("emptied", Vec::new()),
    ];
    for (name, second) in rows {
        let dir = TempDir::new();
        let root = dir.file("N");
        write_file(&format!("{root}/edytowana.md"), &big);
        write_file(&format!("{root}/po niej.md"), "następna".as_bytes());
        let sources = sources_of(&root);
        let path = format!("{root}/edytowana.md");
        let stamp = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .expect("a modification time");
        let changed = Arc::new(AtomicBool::new(false));
        let (flag, content, file) = (changed.clone(), second.clone(), path.clone());
        let options = WriteOptions {
            target_path: dir.file(ZIP_NAME),
            on_read: hook(move |read, offset| {
                if read == "edytowana.md" && offset > 0 && !flag.swap(true, Ordering::SeqCst) {
                    // Rewritten in place, as some editors do (an atomic rename never tears a
                    // read).
                    std::fs::write(file.as_str(), content.as_slice()).expect("rewritten");
                    let again = std::fs::OpenOptions::new()
                        .write(true)
                        .open(file.as_str())
                        .expect("opened again");
                    again
                        .set_modified(stamp + std::time::Duration::from_secs(5))
                        .expect("a modification time");
                }
            }),
            ..WriteOptions::default()
        };
        let result = run_writer(false, sources, options.clone());
        assert!(result.ok(), "{name}: {}", result.detail);
        assert!(changed.load(Ordering::SeqCst), "{name}");
        assert!(result.skipped.is_empty(), "{name}");
        assert_eq!(result.files, 2, "{name}");
        let mut reader = ArchiveReader::new(&options.target_path);
        let info = read_entries(&mut reader);
        assert!(info.ok(), "{name}: {}", info.detail);
        assert_eq!(info.entries.len(), 2, "{name}");
        for entry in &info.entries {
            assert!(reader.verify(entry, None), "{name}");
            let expected: &[u8] = if entry.path == "edytowana.md" {
                &second
            } else {
                "następna".as_bytes()
            };
            assert_eq!(reader.read(entry).as_deref(), Some(expected), "{name}");
        }
    }
}

#[test]
fn a_file_that_keeps_changing_is_reported_not_torn() {
    let dir = TempDir::new();
    let root = dir.file("N");
    write_file(&format!("{root}/log.txt"), &vec![b'x'; 200_000]);
    write_file(&format!("{root}/spokojna.md"), b"ok");
    let sources = sources_of(&root);
    let log = format!("{root}/log.txt");
    let options = WriteOptions {
        target_path: dir.file(ZIP_NAME),
        on_read: hook(move |read, offset| {
            if read == "log.txt" && offset > 0 {
                let mut file = std::fs::OpenOptions::new()
                    .append(true)
                    .open(log.as_str())
                    .expect("opened");
                let _ = file.write_all(b"dopisek");
            }
        }),
        ..WriteOptions::default()
    };
    let result = run_writer(false, sources, options.clone());
    assert!(result.ok(), "{}", result.detail);
    assert_eq!(result.skipped, ["log.txt"]);
    assert_eq!(entry_names(&options.target_path), ["spokojna.md"]);
    let mut reader = ArchiveReader::new(&options.target_path);
    let info = read_entries(&mut reader);
    assert!(reader.verify(&info.entries[0], None));
}

#[test]
fn a_file_gone_meanwhile_is_no_failure() {
    let dir = TempDir::new();
    let root = dir.file("N");
    write_file(&format!("{root}/a.md"), b"a");
    write_file(&format!("{root}/b.md"), b"b");
    let sources = sources_of(&root);
    std::fs::remove_file(format!("{root}/b.md")).expect("removed");
    let options = options_for(&dir.file(ZIP_NAME));
    let result = run_writer(false, sources, options.clone());
    assert!(result.ok(), "{}", result.detail);
    assert_eq!(result.vanished, ["b.md"]);
    assert!(!result.complete());
    assert!(!read_backup_manifest(&options.target_path).complete);
    assert!(result.skipped.is_empty());
    assert_eq!(entry_names(&options.target_path), ["a.md"]);
}

#[test]
fn nothing_archived_is_a_failure() {
    // The drive went between the listing and the run: no ZIP that looks like a good backup.
    for (name, with_config) in [("no files at all", false), ("only the settings left", true)] {
        let dir = TempDir::new();
        let root = dir.file("N");
        write_file(&format!("{root}/a.md"), b"a");
        write_file(&format!("{root}/b.md"), b"b");
        if with_config {
            write_file(&format!("{root}/.brulion/config.json"), b"{}");
        }
        let sources = sources_of(&root);
        std::fs::remove_file(format!("{root}/a.md")).expect("removed");
        std::fs::remove_file(format!("{root}/b.md")).expect("removed");
        let options = options_for(&dir.file(ZIP_NAME));
        let result = run_writer(false, sources, options.clone());
        assert_eq!(result.error, WriteError::NothingArchived, "{name}");
        assert!(
            !std::path::Path::new(&options.target_path).exists(),
            "{name}"
        );
    }
}

#[test]
fn manifests_of_other_archives() {
    let zip = raw_zip(zip_entries![(b"a.md", b"a")], 6);
    let mut other = zip.clone();
    let comment = b"{\"notebook\":\"cudzy\"}";
    let n = other.len();
    other[n - 2] = comment.len() as u8;
    other.extend_from_slice(comment);
    let mut too_long = zip.clone();
    let n = too_long.len();
    too_long[n - 2] = 0xff;
    too_long[n - 1] = 0xff;
    let rows: Vec<(&str, Vec<u8>, bool)> = vec![
        ("no comment", zip.clone(), false),
        ("garbage", b"to nie jest archiwum".to_vec(), false),
        ("empty", Vec::new(), false),
        ("another program's comment", other, false),
        ("a comment longer than the file", too_long, false),
        ("ours", with_manifest(zip, "abc", true), true),
    ];
    for (name, bytes, valid) in rows {
        let dir = TempDir::new();
        let path = dir.file("z.zip");
        write_file(&path, &bytes);
        let manifest = read_backup_manifest(&path);
        assert_eq!(manifest.valid, valid, "{name}");
        if valid {
            assert_eq!(manifest.notebook_id, "abc", "{name}");
            let mut reader = ArchiveReader::new(&path);
            assert!(read_entries(&mut reader).ok(), "{name}"); // a ZIP as before
        }
    }
}

#[cfg(unix)]
#[test]
fn an_unreadable_file_is_reported() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new();
    let root = dir.file("N");
    write_file(&format!("{root}/tajne.md"), b"a");
    write_file(&format!("{root}/jawne.md"), b"b");
    let sources = sources_of(&root);
    std::fs::set_permissions(
        format!("{root}/tajne.md"),
        std::fs::Permissions::from_mode(0o000),
    )
    .expect("modes");
    if std::fs::File::open(format!("{root}/tajne.md")).is_ok() {
        return; // this user can read everything
    }
    let options = options_for(&dir.file(ZIP_NAME));
    let result = run_writer(false, sources, options.clone());
    assert!(result.ok(), "{}", result.detail);
    assert_eq!(result.skipped, ["tajne.md"]);
    assert!(!result.complete());
    assert!(!read_backup_manifest(&options.target_path).complete);
    assert_eq!(entry_names(&options.target_path), ["jawne.md"]);
}

#[cfg(unix)]
#[test]
fn a_link_put_in_a_files_place_is_not_followed() {
    // The notebook's files are listed, then one of them becomes a link to a file outside the
    // notebook (a sync, another program): the backup does not carry that file away.
    let dir = TempDir::new();
    let root = dir.file("N");
    write_file(&format!("{root}/a.md"), b"a");
    write_file(&format!("{root}/żółw.md"), b"b");
    write_file(&dir.file("klucz"), b"tajny klucz spoza notatnika");
    let sources = sources_of(&root);
    assert_eq!(sources.files.len(), 2);
    std::fs::remove_file(format!("{root}/żółw.md")).expect("removed");
    std::os::unix::fs::symlink(dir.file("klucz"), format!("{root}/żółw.md")).expect("a link");
    let options = options_for(&dir.file(ZIP_NAME));
    let result = run_writer(false, sources, options.clone());
    assert!(result.ok(), "{}", result.detail);
    assert_eq!(result.skipped, ["żółw.md"]);
    assert!(result.vanished.is_empty());
    assert!(!result.complete());
    assert_eq!(entry_names(&options.target_path), ["a.md"]);
    let archive = read_file(&options.target_path);
    assert!(
        !archive
            .windows("tajny klucz".len())
            .any(|w| w == "tajny klucz".as_bytes())
    );
}

#[test]
fn a_name_a_backup_may_not_hold_is_left_out_and_reported() {
    // Legal on Linux, a way out of the notebook elsewhere: never written, so that every backup
    // Brulion writes passes its own check.
    let dir = TempDir::new();
    write_file(&dir.file("plik"), b"x");
    let mut sources = Sources::default();
    for path in ["back\\slash.md", "C:plik.md", "zwykły.md"] {
        sources.files.push(SourceFile {
            path: path.to_owned(),
            absolute_path: dir.file("plik"),
            size: 1,
            mtime: 0,
        });
    }
    sources.total_bytes = 3;
    let options = options_for(&dir.file(ZIP_NAME));
    let result = run_writer(false, sources, options.clone());
    assert!(result.ok(), "{}", result.detail);
    assert_eq!(result.skipped, ["back\\slash.md", "C:plik.md"]);
    assert_eq!(entry_names(&options.target_path), ["zwykły.md"]);
}

#[test]
fn cancel_leaves_nothing() {
    for threads in [true, false] {
        let dir = TempDir::new();
        let root = dir.file("N");
        for i in 0..20 {
            write_file(&format!("{root}/plik {i}.md"), &vec![b'x'; 100_000]);
        }
        let sources = sources_of(&root);
        let folder = dir.file("kopie");
        std::fs::create_dir_all(&folder).expect("a folder");
        write_file(
            &format!("{folder}/Brulion-N-2026-10-01-080000.zip"),
            b"starsza",
        );

        let cell: Arc<OnceLock<brulion_backup::Canceller>> = Arc::new(OnceLock::new());
        let reads = Arc::new(AtomicI64::new(0));
        let (handle, counted) = (cell.clone(), reads.clone());
        let options = WriteOptions {
            target_path: format!("{folder}/{ZIP_NAME}"),
            // (Only sets a flag: from any thread.)
            on_read: hook(move |_, _| {
                if counted.fetch_add(1, Ordering::SeqCst) + 1 == 5
                    && let Some(canceller) = handle.get()
                {
                    canceller.cancel();
                }
            }),
            ..WriteOptions::default()
        };
        let writer = BackupWriter::new(sources, options);
        cell.set(writer.canceller()).expect("set once");
        let result = run_task(writer, threads).into_result();
        assert_eq!(result.error, WriteError::Cancelled, "{threads}");
        assert!(result.path.is_empty());
        assert_eq!(
            names_in(&folder),
            ["Brulion-N-2026-10-01-080000.zip"],
            "{threads}"
        );
        assert_eq!(
            read_file(&format!("{folder}/Brulion-N-2026-10-01-080000.zip")),
            b"starsza"
        );
    }
}

#[test]
fn dropping_a_writer_while_it_runs_is_safe() {
    let dir = TempDir::new();
    let root = dir.file("N");
    for i in 0..20 {
        write_file(&format!("{root}/plik {i}.md"), &vec![b'x'; 50_000]);
    }
    let folder = dir.file("kopie");
    std::fs::create_dir_all(&folder).expect("a folder");
    {
        let sources = sources_of(&root);
        let mut writer = BackupWriter::new(sources, options_for(&format!("{folder}/{ZIP_NAME}")));
        // Started, not finished.
        assert!(!writer.step(0));
    }
    assert!(names_in(&folder).is_empty());
}

#[test]
fn a_missing_folder_is_not_created() {
    let dir = TempDir::new();
    write_file(&dir.file("N/a.md"), b"a");
    let sources = sources_of(&dir.file("N"));
    let options = options_for(&dir.file("odpięty dysk/kopie/Brulion-N-2026-11-02-143005.zip"));
    let result = run_writer(false, sources, options);
    assert_eq!(result.error, WriteError::FolderMissing);
    assert!(!std::path::Path::new(&dir.file("odpięty dysk")).exists());
}

#[cfg(unix)]
#[test]
fn an_unwritable_folder_fails_and_keeps_older_backups() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new();
    write_file(&dir.file("N/a.md"), b"a");
    let sources = sources_of(&dir.file("N"));
    let folder = dir.file("kopie");
    write_file(
        &format!("{folder}/Brulion-N-2026-10-01-080000.zip"),
        b"starsza",
    );
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o500)).expect("modes");
    let writable = std::fs::File::create(format!("{folder}/probe")).is_ok();
    if !writable {
        let result = run_writer(false, sources, options_for(&format!("{folder}/{ZIP_NAME}")));
        assert_eq!(result.error, WriteError::FolderUnwritable);
    }
    let _ = std::fs::remove_file(format!("{folder}/probe"));
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).expect("modes");
    assert_eq!(names_in(&folder), ["Brulion-N-2026-10-01-080000.zip"]);
}

#[test]
fn a_size_limit_stops_the_run() {
    let dir = TempDir::new();
    write_file(&dir.file("N/losowe.bin"), &random_bytes(200_000, 7));
    let sources = sources_of(&dir.file("N"));
    let options = WriteOptions {
        target_path: dir.file(ZIP_NAME),
        max_bytes: 50_000,
        ..WriteOptions::default()
    };
    let result = run_writer(false, sources, options.clone());
    assert_eq!(result.error, WriteError::TooLarge);
    assert!(!std::path::Path::new(&options.target_path).exists());
    assert_eq!(names_in(&dir.path()), ["N"]);
}

#[test]
fn a_work_folder_keeps_the_target_folder_clean() {
    // The browser: the temporary file outside the storage's mounts.
    let dir = TempDir::new();
    write_file(&dir.file("N/a.md"), b"a");
    let sources = sources_of(&dir.file("N"));
    let options = WriteOptions {
        target_path: dir.file("kopie/Brulion-N-2026-11-02-143005.zip"),
        create_folder: true,
        work_folder: dir.file("robocze"),
        ..WriteOptions::default()
    };
    let result = run_writer(false, sources, options.clone());
    assert!(result.ok(), "{}", result.detail);
    assert!(std::path::Path::new(&options.target_path).exists());
    assert!(names_in(&options.work_folder).is_empty());
    assert_eq!(entry_names(&options.target_path), ["a.md"]);
}

#[test]
fn entry_paths() {
    use EntryPath::{Ignored, Ok as Fine, Unsafe};
    let rows: Vec<(&str, String, EntryPath)> = vec![
        ("a page", "Żółw.md".into(), Fine),
        ("deep", "a/b c/d.png".into(), Fine),
        ("settings", ".brulion/config.json".into(), Fine),
        ("a colon inside a name", "Spotkanie 10:30.md".into(), Fine),
        ("dots inside a name", "a..b/c...md".into(), Fine),
        ("empty", String::new(), Unsafe),
        ("absolute", "/etc/passwd".into(), Unsafe),
        ("parent", "../poza.md".into(), Unsafe),
        ("parent inside", "a/../../poza.md".into(), Unsafe),
        ("Windows parent with spaces", "a/.. /poza.md".into(), Unsafe),
        ("Windows parent with dots", "a/.../poza.md".into(), Unsafe),
        ("only a dot", "a/./b.md".into(), Unsafe),
        ("backslash", "..\\poza.md".into(), Unsafe),
        ("drive", "C:/Windows/x.md".into(), Unsafe),
        ("drive-relative", "C:x.md".into(), Unsafe),
        ("double slash", "a//b.md".into(), Unsafe),
        ("newline", "a\nb.md".into(), Unsafe),
        ("NUL", "a\0b.md".into(), Unsafe),
        ("DEL", "a\x7f.md".into(), Unsafe),
        ("not NFC", "z\u{307}o\u{301}\u{142}w.md".into(), Unsafe),
        ("trash", ".trash/x.md".into(), Ignored),
        ("git", ".git/config".into(), Ignored),
        (
            "hooks in git, deeper",
            "a/.git/hooks/post-commit".into(),
            Ignored,
        ),
        ("other device state", ".brulion/secret.json".into(), Ignored),
        // The notebook's own files of its settings folder: the dictionary and the comments …
        ("the dictionary", ".brulion/dictionary.txt".into(), Fine),
        (
            "a comment",
            ".brulion/comments/20261129-101200-ania-k3f9.md".into(),
            Fine,
        ),
        (
            "a comment with Polish letters in its name",
            ".brulion/comments/zażółć-gęślą-jaźń.md".into(),
            Fine,
        ),
        // … and nothing else that only looks like them.
        (
            "a file where the comments folder is",
            ".brulion/comments".into(),
            Ignored,
        ),
        (
            "no comment: another extension",
            ".brulion/comments/a.txt".into(),
            Ignored,
        ),
        (
            "no comment: in a folder of the comments folder",
            ".brulion/comments/x/a.md".into(),
            Ignored,
        ),
        (
            "no comment: a hidden file",
            ".brulion/comments/.ukryty.md".into(),
            Ignored,
        ),
        (
            "no comment: a temporary file",
            ".brulion/comments/.brulion-tmp-0123456789abcdef.md".into(),
            Ignored,
        ),
        (
            "no comment: only the extension",
            ".brulion/comments/.md".into(),
            Ignored,
        ),
        (
            "out of the comments folder",
            ".brulion/comments/../../poza.md".into(),
            Unsafe,
        ),
        (
            "out of the comments folder, into git",
            ".brulion/comments/../../.git/config".into(),
            Unsafe,
        ),
        (
            "a backslash in a comment's name",
            ".brulion/comments/..\\..\\poza.md".into(),
            Unsafe,
        ),
        (
            "a comment's name that is not NFC",
            ".brulion/comments/z\u{307}o\u{301}\u{142}w.md".into(),
            Unsafe,
        ),
        (
            "a line break in a comment's name",
            ".brulion/comments/a\nb.md".into(),
            Unsafe,
        ),
        (
            "below the dictionary",
            ".brulion/dictionary.txt/x.md".into(),
            Ignored,
        ),
        (
            "the dictionary with a dot at its end",
            ".brulion/dictionary.txt.".into(),
            Ignored,
        ),
        (
            "the dictionary in another case is no dictionary",
            ".Brulion/dictionary.txt".into(),
            Ignored,
        ),
        (
            "the dictionary's name in upper case",
            ".brulion/DICTIONARY.TXT".into(),
            Ignored,
        ),
        (
            "comments in another case are no comments",
            ".BRULION/comments/a.md".into(),
            Ignored,
        ),
        (
            "the comments folder in another case",
            ".brulion/Comments/a.md".into(),
            Ignored,
        ),
        (
            "the settings folder by its short name",
            "BRULIO~1/dictionary.txt".into(),
            Ignored,
        ),
        (
            "an AI chat stays on its devices",
            ".brulion/chats/wątek.json".into(),
            Ignored,
        ),
        ("temporary", "a/~syncthing~x.tmp".into(), Ignored),
        // The same folders under the other names storage has for them (`paths::is_ignored`): an
        // archive must not put a git hook or an Obsidian plugin where git and Obsidian look.
        ("git in upper case", ".GIT/config".into(), Ignored),
        (
            "git in mixed case, deeper",
            "a/.Git/hooks/post-commit".into(),
            Ignored,
        ),
        ("git with a dot at its end", ".git./config".into(), Ignored),
        (
            "git as an NTFS stream",
            ".git::$INDEX_ALLOCATION/config".into(),
            Ignored,
        ),
        (
            "git by its short name",
            "GIT~1/hooks/pre-commit".into(),
            Ignored,
        ),
        (
            "Obsidian's plugins in another case",
            ".OBSIDIAN/plugins/x/main.js".into(),
            Ignored,
        ),
        (
            "Obsidian by its short name",
            "OBSIDI~1/plugins/x/main.js".into(),
            Ignored,
        ),
        (
            "other device state in another case",
            ".Brulion/secret.json".into(),
            Ignored,
        ),
        (
            "settings in another case are no settings",
            ".Brulion/config.json".into(),
            Ignored,
        ),
        ("the trash in upper case", ".TRASH/x.md".into(), Ignored),
        (
            "Syncthing's patterns in upper case",
            ".STIGNORE".into(),
            Ignored,
        ),
        (
            "a folder of notes about Logseq",
            "Import/Logseq/Strona.md".into(),
            Fine,
        ),
    ];
    for (name, path, expected) in rows {
        assert_eq!(check_entry_path(&path), expected, "{name}");
    }
}

/// `zip` with every `from` replaced by `to` (the same length).
fn patched(mut zip: Vec<u8>, from: &[u8], to: &[u8]) -> Vec<u8> {
    assert_eq!(from.len(), to.len());
    let mut at = 0;
    while at + from.len() <= zip.len() {
        if &zip[at..at + from.len()] == from {
            zip[at..at + from.len()].copy_from_slice(to);
            at += from.len();
        } else {
            at += 1;
        }
    }
    zip
}

#[test]
fn hostile_archives() {
    let zip = |entries: &[(&[u8], &[u8])]| raw_zip(entries, 6);
    // The name is patched in the finished bytes (as the C++ does for what its zip writer refuses).
    let absolute = patched(
        zip(zip_entries![(b"xetc/passwd", b"owned")]),
        b"xetc/passwd",
        b"/etc/passwd",
    );
    let bad_utf8 = patched(zip(zip_entries![(b"zzz.md", b"x")]), b"zzz", b"\xC5\x41z");
    let nul = patched(zip(zip_entries![(b"a_b.md", b"x")]), b"a_b", b"a\0b");
    let mut cut = zip(zip_entries![
        (b"a.md", "treść".as_bytes()),
        (b"b.md", "treść".as_bytes())
    ]);
    cut.truncate(cut.len() - 10);
    let mut half = raw_zip(
        zip_entries![
            (b"a.md", &vec![b'x'; 50_000]),
            (b"b.md", "treść".as_bytes())
        ],
        0,
    );
    half.truncate(30_000);
    use ArchiveProblem as P;
    let rows: Vec<(&str, Vec<u8>, ArchiveProblem)> = vec![
        (
            "zip slip",
            zip(zip_entries![(
                b"../../.config/autostart/x.desktop",
                b"owned"
            )]),
            P::UnsafePath,
        ),
        (
            "zip slip, nested",
            zip(zip_entries![(b"ok/../../poza.md", b"owned")]),
            P::UnsafePath,
        ),
        (
            "zip slip, backslash",
            zip(zip_entries![(b"..\\..\\poza.md", b"owned")]),
            P::UnsafePath,
        ),
        ("absolute", absolute, P::UnsafePath),
        (
            "drive",
            zip(zip_entries![(b"C:/x.md", b"owned")]),
            P::UnsafePath,
        ),
        ("no UTF-8", bad_utf8, P::UnsafePath),
        ("NUL in a name", nul, P::UnsafePath),
        (
            "into the trash",
            zip(zip_entries![(b".trash/x.md", b"owned")]),
            P::IgnoredPath,
        ),
        (
            "into git",
            zip(zip_entries![(b".git/hooks/pre-commit", b"owned")]),
            P::IgnoredPath,
        ),
        (
            "into git in upper case",
            zip(zip_entries![(b".GIT/hooks/pre-commit", b"owned")]),
            P::IgnoredPath,
        ),
        (
            "into git by its short name",
            zip(zip_entries![(b"GIT~1/config", b"[core]\nfsmonitor = calc")]),
            P::IgnoredPath,
        ),
        (
            "into Obsidian's plugins with a dot at the end",
            zip(zip_entries![(b".obsidian./plugins/x/main.js", b"owned")]),
            P::IgnoredPath,
        ),
        // The settings folder holds the notebook's settings, dictionary and comments as files:
        // a folder in the place of one, or anything else there, is nobody's backup.
        (
            "a folder where the dictionary goes",
            zip(zip_entries![
                (b"a.md", b"a"),
                (b".brulion/dictionary.txt/", b"")
            ]),
            P::IgnoredPath,
        ),
        (
            "a folder where the settings go",
            zip(zip_entries![
                (b"a.md", b"a"),
                (b".brulion/config.json/", b"")
            ]),
            P::IgnoredPath,
        ),
        (
            "a folder where a comment goes",
            zip(zip_entries![
                (b"a.md", b"a"),
                (b".brulion/comments/k.md/", b"")
            ]),
            P::IgnoredPath,
        ),
        (
            "the settings folder itself",
            zip(zip_entries![(b"a.md", b"a"), (b".brulion/", b"")]),
            P::IgnoredPath,
        ),
        (
            "zip slip through the comments folder",
            zip(zip_entries![(
                b".brulion/comments/../../.config/autostart/x.desktop",
                b"owned"
            )]),
            P::UnsafePath,
        ),
        (
            "zip slip through the comments folder, backslash",
            zip(zip_entries![(
                b".brulion/comments/..\\..\\poza.md",
                b"owned"
            )]),
            P::UnsafePath,
        ),
        (
            "a script beside the comments",
            zip(zip_entries![(b".brulion/comments/run.sh", b"owned")]),
            P::IgnoredPath,
        ),
        (
            "into the comments folder's own folder",
            zip(zip_entries![(b".brulion/comments/x/k.md", b"owned")]),
            P::IgnoredPath,
        ),
        (
            "other device state beside the dictionary",
            zip(zip_entries![
                (b".brulion/dictionary.txt", b"ok\n"),
                (b".brulion/state.json", b"owned")
            ]),
            P::IgnoredPath,
        ),
        (
            "the dictionary used as a folder",
            zip(zip_entries![
                (b".brulion/dictionary.txt", b"ok\n"),
                (b".brulion/dictionary.txt/x.md", b"owned")
            ]),
            P::IgnoredPath,
        ),
        (
            "the dictionary twice",
            zip(zip_entries![
                (b".brulion/dictionary.txt", b"1\n"),
                (b".brulion/dictionary.txt", b"2\n")
            ]),
            P::Duplicate,
        ),
        (
            "twice",
            zip(zip_entries![(b"a.md", b"1"), (b"a.md", b"2")]),
            P::Duplicate,
        ),
        (
            "a file and a folder",
            zip(zip_entries![(b"a", b"1"), (b"a/b.md", b"2")]),
            P::Duplicate,
        ),
        (
            "a folder and a file",
            zip(zip_entries![(b"a/", b""), (b"a", b"2")]),
            P::Duplicate,
        ),
        ("not a zip", b"to nie jest archiwum".to_vec(), P::NotAZip),
        (
            "a zip's head only",
            "PK\x03\x04 ucięte".as_bytes().to_vec(),
            P::Truncated,
        ),
        ("empty file", Vec::new(), P::NotAZip),
        ("cut short", cut, P::Truncated),
        ("cut in half", half, P::Truncated),
        ("a PNG", b"\x89PNG\r\n\x1a\n....".to_vec(), P::NotAZip),
        // Brulion's manifest does not make a hostile archive any less hostile.
        (
            "zip slip with a manifest",
            with_manifest(zip(zip_entries![(b"../poza.md", b"owned")]), "", true),
            P::UnsafePath,
        ),
    ];
    for (name, bytes, problem) in rows {
        let dir = TempDir::new();
        let path = dir.file(ZIP_NAME);
        write_file(&path, &bytes);
        let mut reader = ArchiveReader::new(&path);
        let info = read_entries(&mut reader);
        assert_eq!(info.problem, problem, "{name}: {}", info.detail);
        assert!(info.entries.is_empty(), "{name}");
        // No control characters of a hostile name reach the log's line.
        assert!(info.detail.chars().all(|c| (c as u32) >= 0x20), "{name}");
    }
}

#[test]
fn a_damaged_entry_fails_its_checksum() {
    let dir = TempDir::new();
    let mut zip = raw_zip(
        zip_entries![(b"a.md", &vec![b'x'; 1000]), (b"b.md", b"ok")],
        0,
    );
    let at = zip
        .windows(1000)
        .position(|w| w.iter().all(|&b| b == b'x'))
        .expect("the stored bytes");
    zip[at + 500] = b'y';
    let path = dir.file("z.zip");
    write_file(&path, &zip);
    let mut reader = ArchiveReader::new(&path);
    let info = read_entries(&mut reader);
    assert!(info.ok(), "{}", info.detail); // the directory is fine
    assert!(!reader.verify(&info.entries[0], None));
    assert!(reader.read(&info.entries[0]).is_none());
    assert!(reader.verify(&info.entries[1], None));
}

#[test]
fn limits() {
    let rows = [
        ("too many entries", 1, 1000, 1000),
        ("an entry too large", 10, 5, 1000),
        ("too much in all", 10, 100, 15),
    ];
    for (name, max_entries, max_entry_bytes, max_total_bytes) in rows {
        let dir = TempDir::new();
        let path = dir.file("z.zip");
        write_file(
            &path,
            &raw_zip(
                zip_entries![(b"a.md", b"0123456789"), (b"b.md", b"0123456789")],
                6,
            ),
        );
        let mut reader = ArchiveReader::new(&path);
        let limits = ArchiveLimits {
            max_entries,
            max_entry_bytes,
            max_total_bytes,
        };
        assert_eq!(
            reader.read_entries(&limits).problem,
            ArchiveProblem::TooLarge,
            "{name}"
        );
    }
}

#[test]
fn a_zip_bombs_claim_is_refused() {
    // The central directory claims 1 TiB in a few compressed bytes: sizes deflate cannot give.
    let mut zip = raw_zip(zip_entries![(b"bomba.md", &vec![b'x'; 100_000])], 6);
    let central = zip
        .windows(4)
        .position(|w| w == b"PK\x01\x02")
        .expect("the central directory");
    zip[central + 24..central + 28].copy_from_slice(&0xFFFF_FF00u32.to_le_bytes());
    let dir = TempDir::new();
    let path = dir.file("z.zip");
    write_file(&path, &zip);
    let mut reader = ArchiveReader::new(&path);
    assert_eq!(read_entries(&mut reader).problem, ArchiveProblem::TooLarge);
}

#[test]
fn random_bytes_never_crash() {
    let dir = TempDir::new();
    let path = dir.file("z.zip");
    let good = raw_zip(
        zip_entries![
            (b"a.md", &vec![b'x'; 5000]),
            (b"folder/b.md", "treść".as_bytes()),
            (b"pusty/", b""),
        ],
        6,
    );
    let mut x = 2026u32;
    let mut next = move |bound: usize| {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        (x >> 4) as usize % bound
    };
    for _ in 0..300 {
        let mut bad = good.clone();
        for _ in 0..8 {
            let at = next(bad.len());
            bad[at] = next(256) as u8;
        }
        write_file(&path, &bad);
        let mut reader = ArchiveReader::new(&path);
        let info = read_entries(&mut reader);
        for entry in &info.entries {
            // Never anything else.
            assert_eq!(check_entry_path(&entry.path), EntryPath::Ok);
            let _ = reader.verify(entry, None);
            let _ = reader.read(entry);
        }
    }
}

// ---- Beyond the C++ rows ----

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(64))]

    /// Any bytes: refused or read, never a panic (the reader is the crate's own).
    #[test]
    fn garbage_is_refused_not_trusted(bytes in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..400)) {
        let dir = TempDir::new();
        let path = dir.file("z.zip");
        write_file(&path, &bytes);
        let mut reader = ArchiveReader::new(&path);
        let info = read_entries(&mut reader);
        for entry in &info.entries {
            let _ = reader.read(entry);
        }
    }

    /// A hostile archive's names: whatever they are, an accepted entry passes `check_entry_path`.
    #[test]
    fn accepted_names_pass_the_check(name in "\\PC{1,30}") {
        let dir = TempDir::new();
        let path = dir.file("z.zip");
        write_file(&path, &raw_zip(zip_entries![(name.as_bytes(), b"x")], 6));
        let mut reader = ArchiveReader::new(&path);
        let info = read_entries(&mut reader);
        for entry in &info.entries {
            proptest::prop_assert_eq!(check_entry_path(&entry.path), EntryPath::Ok);
        }
    }
}

//! `tst_backup_large`: a file above 1 GiB — what a backup and a restore once held in memory
//! whole, so that a restore left it alone — goes through both in pieces: read 64 KiB at a time
//! into the ZIP writer, inflated 64 KiB at a time into a staging file and put in place by the
//! Vault. The file is sparse (no disk is written for it, its holes read as zeros), so the test
//! costs time (every byte is checksummed a few times) and the space of the restored copy: it is
//! `#[ignore]`d (`cargo test -- --ignored`); the same path is walked every run with a file just
//! over the 4 MiB a restore streams.

#[macro_use]
mod common;

use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use brulion_backup::{
    ArchiveReader, RestoreApplier, RestoreCheckOptions, WriteOptions, collect_sources, file_crc32,
    notebook_files, notebook_folders,
};
use common::{TempDir, open_vault, read_file, run_checker, run_writer, write_file};

const MARK: &[u8] = "żółć ąę\n".as_bytes();

/// A sparse file of `size` bytes with a few marks in it.
fn make_sparse(path: &str, size: u64) -> std::io::Result<()> {
    if let Some(parent) = std::path::Path::new(path).parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::File::create(path)?;
    file.set_len(size)?;
    for at in [0, size / 2, size - MARK.len() as u64] {
        file.seek(SeekFrom::Start(at))?;
        file.write_all(MARK)?;
    }
    file.flush()
}

/// The file goes through a backup and a restore into another notebook.
fn through_a_backup_and_a_restore(size: u64, whole_is_refused: bool) {
    let dir = TempDir::new();
    let root_a = dir.file("Źródło");
    let big = "Wielkie/film z podróży żółwia.bin";
    make_sparse(&format!("{root_a}/{big}"), size).expect("a sparse file");
    write_file(&format!("{root_a}/Notatka ąę.md"), "- obok\n".as_bytes());
    let mut source = open_vault(&root_a, "");

    // The backup: the file is read 64 KiB (a piece) at a time, in order, and deflated.
    let reads = Arc::new(AtomicI64::new(0));
    let previous = Arc::new(AtomicI64::new(-1));
    let widest = Arc::new(AtomicI64::new(0));
    let (r, p, w) = (reads.clone(), previous.clone(), widest.clone());
    let hook_path = big.to_owned();
    let options = WriteOptions {
        target_path: dir.file("kopie/Brulion-Źródło-2026-11-23-100000.zip"),
        notebook_id: source.id().to_owned(),
        create_folder: true,
        on_read: Some(Arc::new(move |path: &str, offset: i64| {
            if path != hook_path {
                return;
            }
            r.fetch_add(1, Ordering::SeqCst);
            let before = p.swap(offset, Ordering::SeqCst);
            if before >= 0 && offset > before {
                w.fetch_max(offset - before, Ordering::SeqCst);
            }
        })),
        ..WriteOptions::default()
    };
    let written = run_writer(true, collect_sources(&mut source), options.clone());
    assert!(written.ok(), "{}", written.detail);
    assert!(written.complete());
    assert!(
        widest.load(Ordering::SeqCst) <= 1 << 20,
        "{}",
        widest.load(Ordering::SeqCst)
    );
    assert!(reads.load(Ordering::SeqCst) >= (size / (1 << 20)) as i64);
    // Zeros deflate to almost nothing.
    assert!(
        std::fs::metadata(&options.target_path)
            .expect("the backup")
            .len()
            < 64 << 20
    );

    let mut reader = ArchiveReader::new(&options.target_path);
    let info = reader.read_entries(&Default::default());
    assert!(info.ok(), "{}", info.detail);
    let entry = info
        .entries
        .iter()
        .find(|e| e.path == big)
        .expect("the big file's entry")
        .clone();
    assert_eq!(entry.size, size as i64);
    assert_eq!(
        file_crc32(&format!("{root_a}/{big}"), None),
        Some(entry.crc32)
    );
    if whole_is_refused {
        // Holding it whole is not on offer.
        assert!(reader.read(&entry).is_none());
    }

    // The restore into another notebook: planned, checked, applied through a staging file.
    let root_b = dir.file("Cel");
    write_file(&format!("{root_b}/inna.md"), "- cel\n".as_bytes());
    let state = TempDir::new();
    let mut target = open_vault(&root_b, &state.path());
    let check = run_checker(
        true,
        &options.target_path,
        notebook_files(&mut target),
        notebook_folders(&target),
        RestoreCheckOptions {
            require_manifest: true,
            ..RestoreCheckOptions::default()
        },
    );
    assert!(check.ok(), "{}", check.detail);
    assert!(check.plan.too_large.is_empty());
    assert_eq!(check.plan.to_recreate.len(), 2);

    let mut applier = RestoreApplier::new(check.plan.clone(), &options.target_path);
    let result = loop {
        if let Some(result) = applier.step(&mut target, 8) {
            break result;
        }
    };
    assert!(
        result.ok(),
        "{} {}",
        result.detail,
        result.failed.join(", ")
    );
    assert_eq!(result.recreated, 2);

    let restored = format!("{root_b}/{big}");
    assert_eq!(std::fs::metadata(&restored).expect("restored").len(), size);
    assert_eq!(file_crc32(&restored, None), Some(entry.crc32));
    let mut file = std::fs::File::open(&restored).expect("the restored file");
    for at in [0, size / 2, size - MARK.len() as u64] {
        file.seek(SeekFrom::Start(at)).expect("a seek");
        let mut mark = vec![0u8; MARK.len()];
        file.read_exact(&mut mark).expect("a mark");
        assert_eq!(mark, MARK);
    }
    assert_eq!(
        read_file(&format!("{root_b}/Notatka ąę.md")),
        "- obok\n".as_bytes()
    );
    // Not in the backup: it went to the trash.
    assert!(read_file(&format!("{root_b}/inna.md")).is_empty());
    assert!(target.exists(big));
}

#[test]
fn a_file_over_the_streamed_size_goes_through_a_backup_and_a_restore_in_pieces() {
    through_a_backup_and_a_restore((6 << 20) + 7, false);
}

#[test]
#[ignore = "a sparse file over 1 GiB: slow, and 3 GiB free in the temporary folder"]
fn a_file_over_one_gib_goes_through_a_backup_and_a_restore_in_pieces() {
    if !cfg!(target_os = "linux") {
        return; // a sparse file of this size is made on Linux only
    }
    through_a_backup_and_a_restore((1 << 30) + (5 << 20) + 7, true);
}

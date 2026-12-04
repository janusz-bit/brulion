//! Whole scenarios against the C++ Vault (R6): `tests/oracle/vault_scenarios.py` generates
//! sequences of the vault's operations and of other programs' changes behind its back (Polish and
//! NFD names, letter case, BOMs and CRLF, folders, the trash, the same stat over other bytes);
//! `tests/oracle/vault_scenarios.cpp` ran each through the C++ module on the real disk and kept its
//! dump in `tests/qt_vault_scenarios.txt.gz`. Here each runs through the Rust vault over
//! [`StdFs`] on the real disk (a fresh temporary folder each) and must dump the same, byte for
//! byte: every operation's result and the changes it reported, then the files, folders, trash, the
//! disk's files with their bytes' hashes, History's versions and the trash's metadata.

use std::io::{BufRead, BufReader, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use brulion_vault::{
    ChangeSource, ChangeType, StdFs, Vault, VaultChange, VaultClock, VaultEvent, WriteOutcome,
    change_source_name,
};
use sha2::Digest;

#[derive(Debug)]
struct Clock(AtomicI64);

impl VaultClock for Clock {
    fn now_ms(&self) -> i64 {
        self.0.load(Ordering::Relaxed)
    }
    fn time_zone(&self) -> jiff::tz::TimeZone {
        jiff::tz::TimeZone::UTC
    }
}

fn source_of(s: &str) -> ChangeSource {
    match s {
        "e" => ChangeSource::External,
        "s" => ChangeSource::Sync,
        "i" => ChangeSource::Import,
        "y" => ChangeSource::System,
        _ => ChangeSource::User,
    }
}

fn short_change(c: &VaultChange) -> String {
    let kind = match c.kind {
        ChangeType::Created => "create",
        ChangeType::Modified => "modify",
        ChangeType::Deleted => "delete",
        ChangeType::Renamed => "rename",
    };
    let mut out = format!("{kind}:");
    if !c.old_path.is_empty() {
        out += &format!("{}->", c.old_path);
    }
    out + &format!("{}@{}", c.path, change_source_name(c.source))
}

fn hash_of(bytes: &[u8]) -> String {
    let digest = sha2::Sha256::digest(bytes);
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn outcome_name(o: WriteOutcome) -> &'static str {
    match o {
        WriteOutcome::Written => "written",
        WriteOutcome::Changed => "changed",
        WriteOutcome::Failed => "failed",
    }
}

fn write_behind(root: &str, rel: &str, bytes: &[u8], ms: i64) {
    let abs = format!("{root}/{rel}");
    if let Some(parent) = std::path::Path::new(&abs).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(mut file) = std::fs::File::create(&abs) else {
        return;
    };
    let _ = file.write_all(bytes);
    let _ = file.flush();
    let time = std::time::UNIX_EPOCH + std::time::Duration::from_millis(ms as u64);
    let _ = file.set_modified(time);
}

/// `QDirIterator(root, Files | Hidden | System | NoSymLinks, Subdirectories)`: every file below,
/// links neither listed nor entered, with the hash of its bytes, sorted (`QString`'s order).
fn disk_files(root: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut todo = vec![(root.to_string(), String::new())];
    while let Some((dir, rel)) = todo.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let abs = format!("{dir}/{name}");
            let child = if rel.is_empty() {
                name
            } else {
                format!("{rel}/{name}")
            };
            let Ok(meta) = std::fs::symlink_metadata(&abs) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                todo.push((abs, child));
            } else {
                let bytes = std::fs::read(&abs).unwrap_or_default();
                out.push(format!("{child}={}", hash_of(&bytes)));
            }
        }
    }
    brulion_vault::sort_paths(&mut out);
    out
}

struct TempDir(String);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

static COUNTER: AtomicI64 = AtomicI64::new(0);

fn run(script: &str) -> String {
    let tmp = TempDir(format!(
        "{}/brulion-vault-scenario-{}-{}",
        std::env::temp_dir().display(),
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&tmp.0);
    std::fs::create_dir_all(&tmp.0).unwrap();
    let root = format!("{}/Notatki", tmp.0);
    let clock = Arc::new(Clock(AtomicI64::new(1_791_972_672_000)));
    let mut vault = Vault::new(
        &root,
        &format!("{}/state", tmp.0),
        Arc::new(StdFs::new()),
        clock.clone(),
    );
    let mut out: Vec<String> = Vec::new();
    for op_text in script.split('\u{1e}') {
        let a: Vec<&str> = op_text.split('\u{1f}').collect();
        let arg = |i: usize| a.get(i).copied().unwrap_or("");
        let ok = |b: bool| {
            if b {
                "ok".to_string()
            } else {
                "fail".to_string()
            }
        };
        let op = arg(0);
        vault.take_events();
        let result = match op {
            "o" => ok(vault.open().is_ok()),
            "w" => {
                write_behind(
                    &root,
                    arg(1),
                    arg(2).as_bytes(),
                    arg(3).parse().unwrap_or(0),
                );
                String::new()
            }
            "x" => {
                let abs = format!("{root}/{}", arg(1));
                let real_dir = std::fs::symlink_metadata(&abs).is_ok_and(|m| m.is_dir());
                ok(if real_dir {
                    std::fs::remove_dir_all(&abs).is_ok()
                } else {
                    std::fs::remove_file(&abs).is_ok()
                })
            }
            "m" => {
                let target = format!("{root}/{}", arg(2));
                if let Some(parent) = std::path::Path::new(&target).parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                // QDir::rename(): rename(2), or a refusal when the target exists (Qt checks first
                // for files: QFile::rename semantics via QFileSystemEngine::renameFile).
                let source = format!("{root}/{}", arg(1));
                ok(std::fs::symlink_metadata(&target).is_err()
                    && std::fs::rename(&source, &target).is_ok())
            }
            "d" => ok(std::fs::create_dir_all(format!("{root}/{}", arg(1))).is_ok()),
            "k" => {
                clock
                    .0
                    .store(arg(1).parse().unwrap_or(0), Ordering::Relaxed);
                String::new()
            }
            "T" => ok(vault.write_text(arg(1), arg(2), source_of(arg(3)))),
            "B" => ok(vault.write_binary(arg(1), arg(2).as_bytes(), source_of(arg(3)))),
            "U" => outcome_name(vault.write_text_if_unchanged(
                arg(1),
                arg(2),
                arg(3),
                source_of(arg(4)),
            ))
            .to_string(),
            "C" => format!("={}", vault.create(arg(1), arg(2), source_of(arg(3)))),
            "F" => ok(vault.create_folder(arg(1))),
            "N" => ok(vault.rename(arg(1), arg(2), source_of(arg(3)))),
            "R" => ok(vault.remove(arg(1), source_of(arg(2)))),
            "P" => ok(vault.remove_permanently(arg(1), source_of(arg(2)))),
            "S" => format!("={}", vault.restore(arg(1), source_of(arg(2)))),
            "E" => ok(vault.empty_trash()),
            "Z" => vault.rescan().len().to_string(),
            "r" => match vault.read_text(arg(1)) {
                Some(text) => format!("={text}"),
                None => "fail".to_string(),
            },
            "q" => {
                let exists = if vault.exists(arg(1)) { "yes " } else { "no " };
                let stat = match vault.stat(arg(1)) {
                    None => "-".to_string(),
                    Some(st) if st.is_dir => "dir".to_string(),
                    Some(st) => format!("file {}", st.size),
                };
                format!("{exists}{stat}")
            }
            "e" => format!("={}", vault.existing_case(arg(1))),
            "i" => {
                let info = vault.trash_info(arg(1));
                let at = info
                    .deleted_at_ms
                    .map_or("-".to_string(), |ms| ms.to_string());
                format!("={} {at}", info.original)
            }
            "h" => {
                vault.set_history_reason(arg(1));
                String::new()
            }
            _ => String::new(),
        };
        let reported: Vec<String> = vault
            .take_events()
            .into_iter()
            .filter_map(|e| match e {
                VaultEvent::Changed { changes, .. } => Some(changes),
                _ => None,
            })
            .flatten()
            .map(|c| short_change(&c))
            .collect();
        out.push(format!("{op} {result} | {}", reported.join(", ")));
    }
    let files: Vec<String> = vault
        .files()
        .iter()
        .map(|s| format!("{} {}", s.path, s.size))
        .collect();
    let folders: Vec<String> = vault.folders().iter().map(|s| s.path.clone()).collect();
    let trash: Vec<String> = vault.trash().iter().map(|s| s.path.clone()).collect();
    out.push(format!("files: {}", files.join(", ")));
    out.push(format!("markdown: {}", vault.markdown_files().len()));
    out.push(format!("folders: {}", folders.join(", ")));
    out.push(format!("trash: {}", trash.join(", ")));
    out.push(format!("disk: {}", disk_files(&root).join(", ")));
    if let Some(history) = vault.history().cloned() {
        for path in history.paths() {
            let versions: Vec<String> = history
                .list(&path)
                .iter()
                .map(|e| {
                    format!(
                        "{}:{}@{}",
                        e.reason,
                        hash_of(&history.read_bytes(&e.id).unwrap_or_default()),
                        e.time_ms
                    )
                })
                .collect();
            out.push(format!("history {path}: {}", versions.join(", ")));
        }
    }
    for key in vault.store_ref().keys("trash/") {
        let meta = vault.store_ref().get(&key);
        let empty = brulion_qtjson::Object::new();
        let meta = meta.as_object().unwrap_or(&empty);
        out.push(format!(
            "store {key}: {} {}",
            meta.value("original").as_str().unwrap_or(""),
            meta.value("deletedAt").to_integer()
        ));
    }
    out.push(format!(
        "error: {}",
        if vault.error_string().is_empty() {
            "-"
        } else {
            "set"
        }
    ));
    drop(vault);
    out.join("\n")
}

fn unhex(s: &str) -> String {
    let bytes: Vec<u8> = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect();
    String::from_utf8(bytes).unwrap()
}

/// Does the dump's disk hold two names that are one in NFC ("Książki" written in NFC and in NFD)?
/// Which of them the vault meets first is the order the file system lists a folder in — btrfs's
/// when the C++ was dumped; tmpfs and ext4 list them the other way, and the C++ then answers as
/// the Rust does (checked with tests/oracle/vault_scenarios.cpp on tmpfs, 2026-12-04). Such a
/// scenario's answer is the file system's, not the port's: 6 of the 3000.
fn has_normalization_twins(dump: &str) -> bool {
    use unicode_normalization::UnicodeNormalization;
    let Some(disk) = dump.lines().find_map(|l| l.strip_prefix("disk:")) else {
        return false;
    };
    let mut names: Vec<String> = disk
        .split(", ")
        .filter_map(|entry| entry.trim().rsplit_once('='))
        .map(|(name, _)| name.nfc().collect())
        .collect();
    let all = names.len();
    names.sort();
    names.dedup();
    names.len() != all
}

#[test]
// The C++'s dumps come from Linux's case-sensitive disk; the scenarios use letter case on purpose
// ("projekty" beside "Projekty"), which Windows' and macOS's file systems fold into one name (611
// of 3000 apart on CI's Windows, 2026-12-04) — as the C++ would there.
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "dumped on Linux's case-sensitive disk"
)]
fn scenarios_as_the_cpp_vault_runs_them() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/qt_vault_scenarios.txt.gz"
    );
    let file = std::fs::File::open(path).expect("the oracle's answers");
    let reader = BufReader::new(flate2::read::GzDecoder::new(file));
    let mut total = 0;
    let mut order_dependent = 0;
    let mut failures = Vec::new();
    for line in reader.lines() {
        let line = line.unwrap();
        let Some((input, answer)) = line.split_once('\t') else {
            continue;
        };
        total += 1;
        let script = unhex(input);
        let expected = unhex(answer);
        let got = run(&script);
        if got != expected {
            if has_normalization_twins(&expected) {
                order_dependent += 1;
                continue;
            }
            failures.push((script, expected, got));
        }
    }
    assert!(total > 0);
    if order_dependent > 0 {
        eprintln!(
            "{order_dependent} scenarios with NFC/NFD twins answered by this file system's order"
        );
    }
    if !failures.is_empty() {
        for (script, expected, got) in failures.iter().take(3) {
            eprintln!(
                "--- scenario: {}",
                script.replace('\u{1e}', " ⏎ ").replace('\u{1f}', " · ")
            );
            for (e, g) in expected.lines().zip(got.lines()) {
                if e != g {
                    eprintln!("  C++:  {e}\n  Rust: {g}");
                }
            }
            if expected.lines().count() != got.lines().count() {
                eprintln!(
                    "  (lines: C++ {}, Rust {})",
                    expected.lines().count(),
                    got.lines().count()
                );
            }
        }
        panic!("{} of {total} scenarios differ", failures.len());
    }
    eprintln!("{total} scenarios, no difference");
}

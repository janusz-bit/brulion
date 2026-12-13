use std::io::Write;
use std::sync::Arc;

use brulion_app_shell::{
    AppShell, BackupIntervalKind, BackupsDeleteResult, BackupsListResult, BackupsRestoreResult,
    BackupsRunScheduledResult, ConflictHunkKind, ConflictsListResult, ConflictsResolveResult,
    PlatformKind, ShellConfig, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

fn write_mem(fs: &MemFs, path: &str, bytes: &[u8]) {
    if let Some(parent) = path.rfind('/').filter(|&i| i > 0).map(|i| &path[..i]) {
        fs.create_dir_all(parent);
    }
    let mut w = fs.create_truncate(path).expect("create_truncate");
    w.write_all(bytes).expect("write_all");
    w.sync().expect("sync");
}

fn read_mem_text(fs: &MemFs, path: &str) -> String {
    let bytes = fs
        .read(path, 16 * 1024 * 1024)
        .expect("read")
        .expect("file fits");
    String::from_utf8(bytes).expect("utf8")
}

fn open_test_shell() -> (AppShell, MemFs) {
    let fs = MemFs::new();
    fs.create_dir_all("/vault");
    write_mem(&fs, "/vault/Note.md", b"# Note\n\nline 1\nline 2\nline 3\n");
    let clock = Arc::new(FixedClock::new(
        date(2026, 12, 9).at(10, 0, 0, 0),
        1_796_810_400_000,
    ));
    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::En,
            time_zone: TimeZone::UTC,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .expect("vault.open");
    (shell, fs)
}

#[test]
fn three_way_conflict_lists_hunks_and_resolves_merged_content() {
    let (mut shell, fs) = open_test_shell();

    // Update note once so history records a base snapshot, then simulate a conflict copy.
    shell
        .handle_rpc(
            "page.write",
            json!({ "pageId": "Note.md", "content": "# Note\n\nline 1\nlocal edit\nline 3\n" }),
        )
        .expect("page.write");
    write_mem(
        &fs,
        "/vault/Note.sync-conflict-20261209-100500-DEV1.md",
        b"# Note\n\nline 1\nremote edit\nline 3\n",
    );
    // Reopen vault so file listing sees the external conflict copy.
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .expect("vault.open");

    let listed: ConflictsListResult =
        serde_json::from_value(shell.handle_rpc("conflicts.list", json!({})).unwrap()).unwrap();
    assert_eq!(listed.conflicts.len(), 1);
    let conflict = &listed.conflicts[0];
    assert_eq!(conflict.path, "Note.md");
    assert!(conflict.local_content.contains("local edit"));
    assert!(conflict.remote_content.contains("remote edit"));
    assert!(
        conflict
            .hunks
            .iter()
            .any(|h| h.kind == ConflictHunkKind::Conflict)
    );

    let resolved: ConflictsResolveResult = serde_json::from_value(
        shell
            .handle_rpc(
                "conflicts.resolve",
                json!({
                    "conflictId": conflict.id,
                    "choice": "merged",
                    "mergedContent": "# Note\n\nline 1\nlocal + remote edit\nline 3\n"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(resolved.resolved);
    assert_eq!(resolved.remaining, 0);

    let final_text = read_mem_text(&fs, "/vault/Note.md");
    assert_eq!(
        final_text,
        "# Note\n\nline 1\nlocal + remote edit\nline 3\n"
    );
    assert!(
        fs.metadata("/vault/Note.sync-conflict-20261209-100500-DEV1.md")
            .is_none()
    );
}

#[test]
fn backups_schedule_retention_delete_and_restore_from_external_file() {
    let (mut shell, fs) = open_test_shell();

    // Save schedule & retention config
    let cfg: BackupsListResult = serde_json::from_value(
        shell
            .handle_rpc(
                "backups.saveConfig",
                json!({
                    "enabled": true,
                    "interval": "daily",
                    "keep": 2,
                    "skipIfUnchanged": true,
                    "folder": "/custom-backups"
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(cfg.enabled);
    assert_eq!(cfg.interval, BackupIntervalKind::Daily);
    assert_eq!(cfg.keep, 2);
    assert_eq!(cfg.folder, "/custom-backups");
    assert!(cfg.skip_if_unchanged);

    // First scheduled run creates a backup
    let run1: BackupsRunScheduledResult =
        serde_json::from_value(shell.handle_rpc("backups.runScheduled", json!({})).unwrap())
            .unwrap();
    assert_eq!(run1.decision, "run");
    assert!(run1.created);
    let first_name = run1.backup.expect("first backup").name;

    // Immediate second scheduled run is skipped (not-due)
    let run2: BackupsRunScheduledResult =
        serde_json::from_value(shell.handle_rpc("backups.runScheduled", json!({})).unwrap())
            .unwrap();
    assert_eq!(run2.decision, "not-due");
    assert!(!run2.created);

    // Create two more manual backups -> retention keep=2 prunes the oldest automatically
    let _: Value = shell.handle_rpc("backups.create", json!({})).unwrap();
    let _: Value = shell.handle_rpc("backups.create", json!({})).unwrap();
    let after_prune: BackupsListResult =
        serde_json::from_value(shell.handle_rpc("backups.list", json!({})).unwrap()).unwrap();
    assert_eq!(after_prune.backups.len(), 2);

    // Copy one backup to an external path and test restoreFromFile dryRun + real restore
    let latest_name = after_prune.backups[0].name.clone();
    let zip_bytes = fs
        .read(&format!("/custom-backups/{latest_name}"), 10 * 1024 * 1024)
        .unwrap()
        .unwrap();
    write_mem(&fs, "/external/imported-backup.zip", &zip_bytes);

    // Modify vault note so restore visibly reverts it
    shell
        .handle_rpc(
            "page.write",
            json!({ "pageId": "Note.md", "content": "# Changed\n" }),
        )
        .unwrap();

    let preview: BackupsRestoreResult = serde_json::from_value(
        shell
            .handle_rpc(
                "backups.restoreFromFile",
                json!({
                    "filePath": "/external/imported-backup.zip",
                    "dryRun": true
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(preview.ok);
    assert!(preview.dry_run);
    assert!(!preview.foreign_vault);
    assert!(preview.restored_files >= 1);

    let applied: BackupsRestoreResult = serde_json::from_value(
        shell
            .handle_rpc(
                "backups.restoreFromFile",
                json!({
                    "filePath": "/external/imported-backup.zip",
                    "dryRun": false,
                    "createSafetyBackup": true
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(applied.ok);
    assert!(!applied.dry_run);
    assert!(applied.safety_backup_name.is_some());
    assert!(read_mem_text(&fs, "/vault/Note.md").contains("line 2"));

    // Delete a backup
    let del: BackupsDeleteResult = serde_json::from_value(
        shell
            .handle_rpc("backups.delete", json!({ "backupName": latest_name }))
            .unwrap(),
    )
    .unwrap();
    assert!(del.deleted || first_name != latest_name);
}

fn holds(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

/// A notebook opened at 2026-12-09 10:00 with a clock the test can move.
fn open_shell_with_clock(fs: &MemFs) -> (AppShell, Arc<FixedClock>) {
    let clock = Arc::new(FixedClock::new(
        date(2026, 12, 9).at(10, 0, 0, 0),
        1_796_810_400_000,
    ));
    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        clock.clone(),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            time_zone: TimeZone::UTC,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .expect("vault.open");
    (shell, clock)
}

/// A backup, then the notebook read again as after a restart: the archive a backup wrote is on
/// disk like a file any other program put there.
fn backup_and_reopen(shell: &mut AppShell, clock: &FixedClock) {
    let _: Value = shell
        .handle_rpc("backups.create", json!({}))
        .expect("backups.create");
    clock.advance(60_000);
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .expect("vault.open");
}

/// The default backups folder is inside the notebook (`.brulion-backups`). Its archives are no
/// files of the notebook: a backup that held the backups before it doubled with every run.
#[test]
fn a_backup_never_holds_the_backups_before_it() {
    let fs = MemFs::new();
    fs.create_dir_all("/vault");
    write_mem(&fs, "/vault/Notatka.md", "- zażółć gęślą jaźń\n".as_bytes());
    let (mut shell, clock) = open_shell_with_clock(&fs);

    for _ in 0..3 {
        backup_and_reopen(&mut shell, &clock);
    }

    let listed: BackupsListResult =
        serde_json::from_value(shell.handle_rpc("backups.list", json!({})).unwrap()).unwrap();
    assert_eq!(listed.backups.len(), 3);
    for entry in &listed.backups {
        let bytes = fs
            .read(
                &format!("/vault/.brulion-backups/{}", entry.name),
                16 * 1024 * 1024,
            )
            .expect("read")
            .expect("the archive fits");
        assert!(holds(&bytes, b"Notatka.md"), "{} lost the note", entry.name);
        assert!(
            !holds(&bytes, b".brulion-backups/"),
            "{} holds an older backup",
            entry.name
        );
    }
    let sizes: Vec<u64> = listed.backups.iter().map(|b| b.size_bytes).collect();
    let largest = sizes.iter().copied().max().unwrap_or(0);
    let smallest = sizes.iter().copied().min().unwrap_or(0);
    assert!(largest < smallest * 2, "the archives grow: {sizes:?}");

    // No view of the notebook's files shows them.
    let attachments = shell
        .handle_rpc("attachments.list", json!({}))
        .expect("attachments.list");
    assert!(
        !attachments.to_string().contains(".brulion-backups"),
        "{attachments}"
    );

    // The next day nothing was written: the schedule finds the notebook as the last backup
    // left it, instead of a notebook "changed" by that backup's own file.
    clock.advance(26 * 60 * 60 * 1000);
    let run: BackupsRunScheduledResult =
        serde_json::from_value(shell.handle_rpc("backups.runScheduled", json!({})).unwrap())
            .unwrap();
    assert_eq!(run.decision, "unchanged", "{}", run.message);
    assert!(!run.created);
}

/// A backups folder the user chose inside the notebook is a folder of the notebook: its notes
/// are backed up, the archives beside them are not.
#[test]
fn a_backups_folder_inside_the_notebook_keeps_its_notes_and_drops_its_archives() {
    let fs = MemFs::new();
    fs.create_dir_all("/vault");
    write_mem(&fs, "/vault/Notatka.md", "- żółw\n".as_bytes());
    write_mem(
        &fs,
        "/vault/Kopie/Instrukcja.md",
        "- jak odtworzyć kopię\n".as_bytes(),
    );
    let (mut shell, clock) = open_shell_with_clock(&fs);
    shell
        .handle_rpc(
            "backups.saveConfig",
            json!({
                "enabled": true,
                "interval": "daily",
                "keep": 5,
                "skipIfUnchanged": true,
                "folder": "/vault/Kopie"
            }),
        )
        .expect("backups.saveConfig");

    backup_and_reopen(&mut shell, &clock);
    backup_and_reopen(&mut shell, &clock);

    let listed: BackupsListResult =
        serde_json::from_value(shell.handle_rpc("backups.list", json!({})).unwrap()).unwrap();
    assert_eq!(listed.backups.len(), 2);
    for entry in &listed.backups {
        let bytes = fs
            .read(&format!("/vault/Kopie/{}", entry.name), 16 * 1024 * 1024)
            .expect("read")
            .expect("the archive fits");
        assert!(holds(&bytes, b"Kopie/Instrukcja.md"), "{}", entry.name);
        for other in &listed.backups {
            assert!(
                !holds(&bytes, format!("Kopie/{}", other.name).as_bytes()),
                "{} holds {}",
                entry.name,
                other.name
            );
        }
    }
}

//! `tst_gitcli.cpp`: the parsers without git — `git status --porcelain=v2 --branch -z` (branch
//! headers, ordinary / renamed / copied / unmerged / untracked / ignored entries, staged and
//! unstaged letters, submodules), `git diff --numstat -z` and `--raw -z` (alone and together,
//! renames, binary files), `git worktree list --porcelain` with and without -z, `git branch
//! --format`, the URL `gh pr create` prints, history, remotes, gh's JSON, cloning, patches and
//! the shared rules. Paths with spaces, tabs, newlines and Polish letters; garbage and truncated
//! records never panic and are skipped.

#![allow(clippy::type_complexity)] // (the tables of rows)

use brulion_gitcli::*;

/// Every token followed by a NUL, as git's -z output.
fn z(tokens: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    for t in tokens {
        out.extend_from_slice(t.as_bytes());
        out.push(0);
    }
    out
}

const OID1: &str = "61780798228d17af2d34fce4cfbdf35556832472";
const OID2: &str = "78981922613b2afb6025042ff6bd878ac1994e85";

fn ordinary_sub(xy: &str, path: &[u8], sub: &str) -> Vec<u8> {
    let mut out = format!("1 {xy} {sub} 100644 100644 100644 {OID1} {OID2} ").into_bytes();
    out.extend_from_slice(path);
    out
}

fn ordinary(xy: &str, path: &str) -> Vec<u8> {
    ordinary_sub(xy, path.as_bytes(), "N...")
}

fn cat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

fn branch(name: &str, remote: bool, upstream: &str) -> Branch {
    Branch {
        name: name.to_owned(),
        remote,
        upstream: upstream.to_owned(),
        ..Branch::default()
    }
}

#[test]
fn picked_branches() {
    // Local ones first, then the remote-tracking ones no local branch tracks; the default is
    // origin's HEAD (its local branch, and the remote one), else main, master or trunk.
    let list = [
        branch("origin/rozwój", true, ""),
        branch("rozwój", false, "origin/rozwój"),
        branch("origin/obcy", true, ""),
        branch("żółw", false, ""),
    ];
    let rows: [(&str, &str, &[&str]); 2] = [
        (
            "origin's HEAD",
            "origin/rozwój",
            &["rozwój*", "żółw", "origin/obcy"],
        ),
        (
            "main without origin's HEAD",
            "",
            &["rozwój", "żółw", "origin/obcy"],
        ),
    ];
    for (name, origin_head, expected) in rows {
        let got: Vec<String> = picker_branches(&list, origin_head)
            .iter()
            .map(|p| format!("{}{}", p.branch.name, if p.is_default { "*" } else { "" }))
            .collect();
        assert_eq!(got, expected, "{name}");
    }
    // master among the local ones, without origin's HEAD.
    let master = picker_branches(
        &[branch("funkcja", false, ""), branch("master", false, "")],
        "",
    );
    assert_eq!(master.len(), 2);
    assert!(!master[0].is_default);
    assert!(master[1].is_default);
    // A remote one that is origin's HEAD and tracked by none: the default too.
    let remote_only = picker_branches(&[branch("origin/main", true, "")], "origin/main");
    assert!(remote_only[0].is_default);
}

// ---- status ------------------------------------------------------------------------------------

#[test]
fn status_branch() {
    let rows: [(&str, Vec<u8>, &str, &str, bool, bool, &str, u32, u32, bool); 8] = [
        (
            "tracking",
            z(&[
                "# branch.oid 61780798228d17af2d34fce4cfbdf35556832472",
                "# branch.head main",
                "# branch.upstream origin/main",
                "# branch.ab +3 -12",
            ]),
            OID1,
            "main",
            false,
            false,
            "origin/main",
            3,
            12,
            false,
        ),
        (
            "no upstream",
            z(&[
                "# branch.oid 61780798228d17af2d34fce4cfbdf35556832472",
                "# branch.head funkcja/żółw",
            ]),
            OID1,
            "funkcja/żółw",
            false,
            false,
            "",
            0,
            0,
            false,
        ),
        (
            "initial",
            z(&["# branch.oid (initial)", "# branch.head main"]),
            "",
            "main",
            false,
            true,
            "",
            0,
            0,
            false,
        ),
        (
            "detached",
            z(&[
                "# branch.oid 61780798228d17af2d34fce4cfbdf35556832472",
                "# branch.head (detached)",
            ]),
            OID1,
            "",
            true,
            false,
            "",
            0,
            0,
            false,
        ),
        (
            "upstream gone",
            z(&[
                "# branch.oid 61780798228d17af2d34fce4cfbdf35556832472",
                "# branch.head stara",
                "# branch.upstream origin/stara",
            ]),
            OID1,
            "stara",
            false,
            false,
            "origin/stara",
            0,
            0,
            true,
        ),
        (
            "bad ab",
            z(&[
                "# branch.head main",
                "# branch.upstream origin/main",
                "# branch.ab 3 12",
            ]),
            "",
            "main",
            false,
            false,
            "origin/main",
            0,
            0,
            true,
        ),
        (
            "negative ab",
            z(&[
                "# branch.head main",
                "# branch.upstream o/m",
                "# branch.ab +-1 --2",
            ]),
            "",
            "main",
            false,
            false,
            "o/m",
            0,
            0,
            true,
        ),
        ("empty", Vec::new(), "", "", false, false, "", 0, 0, false),
    ];
    for (name, data, oid, head, detached, initial, upstream, ahead, behind, gone) in rows {
        let s = parse_status(&data);
        assert_eq!(s.branch.oid, oid, "{name}");
        assert_eq!(s.branch.head, head, "{name}");
        assert_eq!(s.branch.detached, detached, "{name}");
        assert_eq!(s.branch.initial, initial, "{name}");
        assert_eq!(s.branch.upstream, upstream, "{name}");
        assert_eq!(s.branch.ahead, ahead, "{name}");
        assert_eq!(s.branch.behind, behind, "{name}");
        assert_eq!(s.branch.upstream_gone(), gone, "{name}");
        assert!(s.entries.is_empty(), "{name}");
        assert_eq!(s.skipped, 0, "{name}");
    }
}

#[test]
fn status_entries() {
    let mut data = z(&[
        "# branch.oid 61780798228d17af2d34fce4cfbdf35556832472",
        "# branch.head main",
        "# stash 2",
    ]);
    for (xy, path) in [
        (".M", "sub/a.txt"),
        ("A.", "nowy plik.md"),
        ("MM", "both.txt"),
        ("D.", "usunięty.txt"),
        (".D", "gone.txt"),
    ] {
        data.extend(ordinary(xy, path));
        data.push(0);
    }
    data.extend(
        format!("2 R. N... 100644 100644 100644 {OID1} {OID1} R100 d e.txt\0b c.txt\0").bytes(),
    );
    data.extend(
        format!("2 C. N... 100644 100644 100644 {OID1} {OID1} C75 kopia.txt\0orig.txt\0").bytes(),
    );
    data.extend(z(&[
        "? zażółć gęślą.txt",
        "? new/deep/file",
        "! build/out.o",
    ]));

    let s = parse_status(&data);
    assert_eq!(s.skipped, 0);
    assert_eq!(s.stash_count, 2);
    assert_eq!(s.entries.len(), 10);

    let m = &s.entries[0];
    assert_eq!(m.kind, EntryKind::Ordinary);
    assert_eq!(m.staged, '.');
    assert_eq!(m.unstaged, 'M');
    assert_eq!(m.path, "sub/a.txt");
    assert_eq!(m.head_mode, 0o100644);
    assert_eq!(m.worktree_mode, 0o100644);
    assert!(!m.submodule);

    assert_eq!(s.entries[1].staged, 'A');
    assert_eq!(s.entries[1].path, "nowy plik.md");
    assert_eq!(s.entries[2].staged, 'M');
    assert_eq!(s.entries[2].unstaged, 'M');
    assert_eq!(s.entries[3].path, "usunięty.txt");

    let r = &s.entries[5];
    assert_eq!(r.kind, EntryKind::Renamed);
    assert_eq!(r.staged, 'R');
    assert_eq!(r.path, "d e.txt");
    assert_eq!(r.old_path, "b c.txt");
    assert_eq!(r.score, 100);

    let c = &s.entries[6];
    assert_eq!(c.kind, EntryKind::Copied);
    assert_eq!(c.path, "kopia.txt");
    assert_eq!(c.old_path, "orig.txt");
    assert_eq!(c.score, 75);

    assert_eq!(s.entries[7].kind, EntryKind::Untracked);
    assert_eq!(s.entries[7].path, "zażółć gęślą.txt");
    assert_eq!(s.entries[8].path, "new/deep/file");
    assert_eq!(s.entries[9].kind, EntryKind::Ignored);
    assert_eq!(s.entries[9].path, "build/out.o");
}

#[test]
fn status_paths_as_written() {
    let rows: [(&str, &str); 7] = [
        ("spaces", "  spaces  around .txt"),
        ("newline", "line\nbreak.txt"),
        ("tab", "tab\there"),
        ("polish", "Źdźbło/ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ.md"),
        ("quotes", "\"quoted\" \\back.txt"),
        ("emoji", "notatki/🦕.md"),
        ("looks like a record", "1 .M N... x"),
    ];
    for (name, path) in rows {
        let mut data = ordinary(".M", path);
        data.push(0);
        data.extend(format!("? {path}\0").bytes());
        data.extend(
            format!("2 R. N... 100644 100644 100644 {OID1} {OID1} R90 {path}\0{path}.old\0")
                .bytes(),
        );
        let s = parse_status(&data);
        assert_eq!(s.skipped, 0, "{name}");
        assert_eq!(s.entries.len(), 3, "{name}");
        assert_eq!(s.entries[0].path, path, "{name}");
        assert_eq!(s.entries[1].path, path, "{name}");
        assert_eq!(s.entries[2].path, path, "{name}");
        assert_eq!(s.entries[2].old_path, format!("{path}.old"), "{name}");
    }
}

#[test]
fn status_unmerged_and_submodule() {
    let mut data =
        format!("u UU N... 100644 100644 100644 100644 {OID1} {OID2} {OID1} konflikt ł.txt\0")
            .into_bytes();
    data.extend(
        format!("u AA N... 000000 100644 100644 100644 {OID1} {OID2} {OID1} both added\0").bytes(),
    );
    data.extend(ordinary_sub(".M", b"vendor/lib", "SC.."));
    data.push(0);
    let s = parse_status(&data);
    assert_eq!(s.skipped, 0);
    assert_eq!(s.entries.len(), 3);
    assert_eq!(s.entries[0].kind, EntryKind::Unmerged);
    assert_eq!(s.entries[0].path, "konflikt ł.txt");
    assert_eq!(s.entries[0].staged, 'U');
    assert_eq!(change_of(&s.entries[0]), Change::Conflicted);
    assert_eq!(s.entries[1].path, "both added");
    assert_eq!(change_of(&s.entries[1]), Change::Conflicted);
    assert!(s.entries[2].submodule);
    assert_eq!(change_of(&s.entries[2]), Change::Modified);
}

#[test]
fn status_malformed() {
    let rows: [(&str, Vec<u8>, usize); 13] = [
        (
            "garbage",
            b"\x01\x02\xff\xfe garbage \0 more\0\0\0".to_vec(),
            0,
        ),
        ("newline output", b"1 .M N... 100644\n? x\n".to_vec(), 0),
        ("unknown kind", z(&["x whatever", "? fine.txt"]), 1),
        (
            "bad xy",
            cat(&[&ordinary("?M", "a"), b"\0", &ordinary(".M", "b"), b"\0"]),
            1,
        ),
        ("short ordinary", z(&["1 .M N... 100644 100644", "? ok"]), 1),
        (
            "no path",
            format!("1 .M N... 100644 100644 100644 {OID1} {OID2} \0").into_bytes(),
            0,
        ),
        (
            "bad mode",
            format!("1 .M N... 1o0644 100644 100644 {OID1} {OID2} p\0").into_bytes(),
            0,
        ),
        (
            "bad hash",
            format!("1 .M N... 100644 100644 100644 zz {OID2} p\0").into_bytes(),
            0,
        ),
        (
            "rename truncated",
            format!("2 R. N... 100644 100644 100644 {OID1} {OID1} R100 new name").into_bytes(),
            0,
        ),
        (
            "rename bad score",
            format!("2 R. N... 100644 100644 100644 {OID1} {OID1} X100 n\0o\0").into_bytes(),
            0,
        ),
        (
            "last record cut",
            cat(&[&z(&["? a"]), b"1 .M N... 1006"]),
            1,
        ),
        ("empty untracked", z(&["? ", "?"]), 0),
        ("only NULs", vec![0; 64], 0),
    ];
    for (name, data, entries) in rows {
        assert_eq!(parse_status(&data).entries.len(), entries, "{name}");
    }
}

#[test]
fn change_of_entries() {
    use Change as C;
    use EntryKind as K;
    let rows: [(&str, EntryKind, char, char, Change); 13] = [
        ("worktree modified", K::Ordinary, '.', 'M', C::Modified),
        ("staged modified", K::Ordinary, 'M', '.', C::Modified),
        ("type changed", K::Ordinary, 'T', '.', C::Modified),
        ("added", K::Ordinary, 'A', '.', C::Added),
        ("added then modified", K::Ordinary, 'A', 'M', C::Added),
        ("staged deletion", K::Ordinary, 'D', '.', C::Deleted),
        ("worktree deletion", K::Ordinary, '.', 'D', C::Deleted),
        ("modified then deleted", K::Ordinary, 'M', 'D', C::Deleted),
        ("renamed", K::Renamed, 'R', '.', C::Renamed),
        ("copied", K::Copied, 'C', '.', C::Added),
        ("unmerged", K::Unmerged, 'U', 'U', C::Conflicted),
        ("untracked", K::Untracked, '?', '?', C::Untracked),
        ("ignored", K::Ignored, '!', '!', C::Ignored),
    ];
    for (name, kind, x, y, change) in rows {
        let e = StatusEntry {
            kind,
            staged: x,
            unstaged: y,
            ..StatusEntry::default()
        };
        assert_eq!(change_of(&e), change, "{name}");
    }
}

#[test]
fn change_names_and_letters() {
    assert_eq!(change_name(Change::Modified), "modified");
    assert_eq!(change_name(Change::Added), "added");
    assert_eq!(change_name(Change::Deleted), "deleted");
    assert_eq!(change_name(Change::Renamed), "renamed");
    assert_eq!(change_name(Change::Untracked), "untracked");
    assert_eq!(change_name(Change::Conflicted), "conflicted");
    assert_eq!(change_letter(Change::Modified), "M");
    assert_eq!(change_letter(Change::Added), "A");
    assert_eq!(change_letter(Change::Deleted), "D");
    assert_eq!(change_letter(Change::Renamed), "R");
    assert_eq!(change_letter(Change::Untracked), "U");
    assert_eq!(change_letter(Change::Conflicted), "C");
    assert_eq!(change_of_raw_status('A'), Change::Added);
    assert_eq!(change_of_raw_status('C'), Change::Added);
    assert_eq!(change_of_raw_status('D'), Change::Deleted);
    assert_eq!(change_of_raw_status('M'), Change::Modified);
    assert_eq!(change_of_raw_status('T'), Change::Modified);
    assert_eq!(change_of_raw_status('R'), Change::Renamed);
    assert_eq!(change_of_raw_status('U'), Change::Conflicted);
}

// ---- diff --------------------------------------------------------------------------------------

#[test]
fn numstat() {
    let rows: [(&str, Vec<u8>, &[&str], &[&str], &[u32], &[u32], &[bool]); 5] = [
        (
            "plain",
            z(&["1\t0\tsub/a.txt", "12\t3\tzażółć gęślą.txt"]),
            &["sub/a.txt", "zażółć gęślą.txt"],
            &["", ""],
            &[1, 12],
            &[0, 3],
            &[false, false],
        ),
        (
            "binary",
            z(&["-\t-\tobraz.png"]),
            &["obraz.png"],
            &[""],
            &[0],
            &[0],
            &[true],
        ),
        (
            "rename",
            z(&["0\t0\t", "b c.txt", "d e.txt", "5\t1\tnext"]),
            &["d e.txt", "next"],
            &["b c.txt", ""],
            &[0, 5],
            &[0, 1],
            &[false, false],
        ),
        (
            "tab and newline in path",
            z(&["2\t2\ta\tb\nc"]),
            &["a\tb\nc"],
            &[""],
            &[2],
            &[2],
            &[false],
        ),
        ("empty", Vec::new(), &[], &[], &[], &[], &[]),
    ];
    for (name, data, paths, old_paths, additions, deletions, binary) in rows {
        let entries = parse_numstat(&data);
        assert_eq!(entries.len(), paths.len(), "{name}");
        for (i, e) in entries.iter().enumerate() {
            assert_eq!(e.path, paths[i], "{name}");
            assert_eq!(e.old_path, old_paths[i], "{name}");
            assert_eq!(e.additions, additions[i], "{name}");
            assert_eq!(e.deletions, deletions[i], "{name}");
            assert_eq!(e.binary, binary[i], "{name}");
        }
    }
}

#[test]
fn numstat_malformed() {
    let rows: [(&str, Vec<u8>, usize); 8] = [
        ("no tabs", z(&["garbage", "1\t2\tok"]), 1),
        ("one tab", z(&["1\tx"]), 0),
        ("words", z(&["one\ttwo\tpath"]), 0),
        ("negative", z(&["-1\t2\tpath"]), 0),
        ("half binary", z(&["-\t2\tpath"]), 0),
        ("rename truncated", z(&["1\t1\t", "old only"]), 0),
        ("no NUL at the end", b"3\t4\tlast".to_vec(), 1),
        ("bytes", b"\xff\xfe\t\x01\t\x02".to_vec(), 0),
    ];
    for (name, data, entries) in rows {
        assert_eq!(parse_numstat(&data).len(), entries, "{name}");
    }
}

#[test]
fn raw_diff() {
    let data = z(&[
        ":100644 100644 abaddc0b9edd523c69166a2c9f3a9e31a4c873e3 658dd9d519864a95c710a75d0febf5de2289663a M",
        "mod.txt",
        ":000000 100644 0000000000000000000000000000000000000000 8ba3a16384aacc37d01564b28401755ce8053f51 A",
        "new/deep/nowy plik ś.txt",
        ":100644 000000 9d80ddb4cc7365318accecc8f8084993ecf72e69 0000000000000000000000000000000000000000 D",
        "del.txt",
        ":100644 100644 61780798228d17af2d34fce4cfbdf35556832472 61780798228d17af2d34fce4cfbdf35556832472 R100",
        "b c.txt",
        "d e.txt",
        ":160000 160000 61780798228d17af2d34fce4cfbdf35556832472 78981922613b2afb6025042ff6bd878ac1994e85 M",
        "vendor/lib",
        ":100644 120000 61780798228d17af2d34fce4cfbdf35556832472 78981922613b2afb6025042ff6bd878ac1994e85 T",
        "link",
    ]);
    let d = parse_diff(&data);
    assert!(d.numstat.is_empty());
    assert_eq!(d.raw.len(), 6);
    assert_eq!(d.raw[0].status, 'M');
    assert_eq!(d.raw[0].path, "mod.txt");
    assert_eq!(d.raw[0].old_mode, 0o100644);
    assert_eq!(d.raw[0].old_oid, "abaddc0b9edd523c69166a2c9f3a9e31a4c873e3");
    assert_eq!(d.raw[1].status, 'A');
    assert_eq!(d.raw[1].old_mode, 0);
    assert_eq!(d.raw[1].path, "new/deep/nowy plik ś.txt");
    assert_eq!(d.raw[2].status, 'D');
    assert_eq!(d.raw[2].new_mode, 0);
    assert_eq!(d.raw[3].status, 'R');
    assert_eq!(d.raw[3].score, 100);
    assert_eq!(d.raw[3].old_path, "b c.txt");
    assert_eq!(d.raw[3].path, "d e.txt");
    assert_eq!(d.raw[4].new_mode, GITLINK_MODE);
    assert_eq!(d.raw[5].new_mode, SYMLINK_MODE);
    assert_eq!(d.raw[5].status, 'T');
}

#[test]
fn raw_and_numstat_together() {
    // `git diff-tree -r -z -M --raw --numstat` (as seen from git 2.56).
    let data = z(&[
        ":100644 100644 61780798228d17af2d34fce4cfbdf35556832472 61780798228d17af2d34fce4cfbdf35556832472 R100",
        "b c.txt",
        "d e.txt",
        ":000000 100644 0000000000000000000000000000000000000000 b68025345d5301abad4d9ec9166f455243a0d746 A",
        "zażółć gęślą.txt",
        "0\t0\t",
        "b c.txt",
        "d e.txt",
        "1\t0\tzażółć gęślą.txt",
    ]);
    let d = parse_diff(&data);
    assert_eq!(d.raw.len(), 2);
    assert_eq!(d.numstat.len(), 2);
    assert_eq!(d.raw[0].path, "d e.txt");
    assert_eq!(d.raw[1].path, "zażółć gęślą.txt");
    assert_eq!(d.numstat[0].path, "d e.txt");
    assert_eq!(d.numstat[0].old_path, "b c.txt");
    assert_eq!(d.numstat[1].additions, 1);
}

#[test]
fn raw_malformed() {
    // A header without its path, a bad status, a short header: skipped or dropped, no panic.
    assert_eq!(parse_diff(&z(&[":100644 100644 abcd abcd M"])).raw.len(), 0);
    assert_eq!(
        parse_diff(&z(&[":100644 100644 abcd abcd Q", "p"]))
            .raw
            .len(),
        0
    );
    assert_eq!(parse_diff(&z(&[":100644 abcd", "p"])).raw.len(), 0);
    assert_eq!(
        parse_diff(&z(&[":100644 100644 abcd abcd R100", "only old"]))
            .raw
            .len(),
        0
    );
    assert_eq!(parse_diff(&z(&[":", ":::", "::: :"])).raw.len(), 0);
    let ok = parse_diff(&z(&[":100644 100644 abcd abcd M", "p", ":junk", "1\t1\tp"]));
    assert_eq!(ok.raw.len(), 1);
    assert_eq!(ok.numstat.len(), 1);
}

// ---- worktrees ---------------------------------------------------------------------------------

#[test]
fn worktrees_nul() {
    let data = z(&[
        "worktree /home/ja/projekt",
        "HEAD e7d0f3081712448569561c1efb757927caf94140",
        "branch refs/heads/main",
        "",
        "worktree /home/ja/wt/gałąź z\nnową linią",
        "HEAD 61780798228d17af2d34fce4cfbdf35556832472",
        "branch refs/heads/funkcja/ćma",
        "locked na dysku USB",
        "",
        "worktree /tmp/odłączony",
        "HEAD 78981922613b2afb6025042ff6bd878ac1994e85",
        "detached",
        "prunable gitdir file points to non-existent location",
        "",
        "worktree /srv/goły.git",
        "bare",
        "",
    ]);
    let w = parse_worktrees(&data);
    assert_eq!(w.len(), 4);
    assert_eq!(w[0].path, "/home/ja/projekt");
    assert_eq!(w[0].branch, "main");
    assert_eq!(w[0].head, "e7d0f3081712448569561c1efb757927caf94140");
    assert!(!w[0].locked);
    assert_eq!(w[1].path, "/home/ja/wt/gałąź z\nnową linią");
    assert_eq!(w[1].branch, "funkcja/ćma");
    assert!(w[1].locked);
    assert_eq!(w[1].lock_reason, "na dysku USB");
    assert!(w[2].detached);
    assert!(w[2].branch.is_empty());
    assert!(w[2].prunable);
    assert_eq!(
        w[2].prunable_reason,
        "gitdir file points to non-existent location"
    );
    assert!(w[3].bare);
    assert!(w[3].head.is_empty());
}

#[test]
fn worktrees_newlines() {
    let data = "worktree /home/ja/projekt\r\nHEAD e7d0f30817\r\nbranch refs/heads/main\r\n\r\n\
                worktree /home/ja/inny\nHEAD 61780798\nlocked\n";
    let w = parse_worktrees(data.as_bytes());
    assert_eq!(w.len(), 2);
    assert_eq!(w[0].path, "/home/ja/projekt");
    assert_eq!(w[0].branch, "main");
    assert_eq!(w[1].path, "/home/ja/inny");
    assert!(w[1].locked);
    assert!(w[1].lock_reason.is_empty());
}

#[test]
fn worktrees_windows() {
    // git for Windows: drive letters and '/' (-z), CRLF where a tool in between made them.
    let nul = z(&[
        "worktree C:/Users/Łucja/projekt",
        "HEAD e7d0f3081712448569561c1efb757927caf94140",
        "branch refs/heads/main",
        "",
        "worktree C:/Users/Łucja/.brulion/worktrees/projekt/żółw",
        "HEAD 6178079823bf7b4fc6ddbb1af1d5bf9a5e5e9e2c",
        "branch refs/heads/brulion/żółw",
        "",
    ]);
    let w = parse_worktrees(&nul);
    assert_eq!(w.len(), 2);
    assert_eq!(w[0].path, "C:/Users/Łucja/projekt");
    assert_eq!(w[1].path, "C:/Users/Łucja/.brulion/worktrees/projekt/żółw");
    assert_eq!(w[1].branch, "brulion/żółw");
    let crlf = parse_worktrees(
        "worktree D:/repo z spacją\r\nHEAD 61780798\r\ndetached\r\nlocked w użyciu\r\n\r\n"
            .as_bytes(),
    );
    assert_eq!(crlf.len(), 1);
    assert_eq!(crlf[0].path, "D:/repo z spacją");
    assert!(crlf[0].detached);
    assert_eq!(crlf[0].lock_reason, "w użyciu");
}

#[test]
fn worktrees_malformed() {
    assert!(parse_worktrees(b"").is_empty());
    assert!(parse_worktrees(&z(&["HEAD abc", "branch refs/heads/x", ""])).is_empty()); // no "worktree" line
    assert!(parse_worktrees(&z(&["worktree ", "HEAD abc"])).is_empty()); // no path
    assert_eq!(
        parse_worktrees(&z(&["worktree /a", "unknown thing", "HEAD"])).len(),
        1
    );
    assert_eq!(parse_worktrees(b"\xff\xfe\x00worktree /b\x00").len(), 1);
}

// ---- branches ----------------------------------------------------------------------------------

#[test]
fn branches() {
    // Fields: refname, objectname, upstream:short, upstream:track,nobracket, HEAD, worktreepath,
    // symref — each followed by a NUL, the record by a newline.
    let mut data = Vec::new();
    let mut record = |fields: [&str; 7]| {
        data.extend(z(&fields));
        data.push(b'\n');
    };
    record([
        "refs/heads/main",
        OID1,
        "origin/main",
        "ahead 2, behind 5",
        "*",
        "/home/ja/projekt",
        "",
    ]);
    record([
        "refs/heads/funkcja/żółw",
        OID2,
        "",
        "",
        " ",
        "/home/ja/wt/żółw",
        "",
    ]);
    record([
        "refs/heads/stara",
        OID2,
        "origin/stara",
        "gone",
        " ",
        "",
        "",
    ]);
    record([
        "refs/heads/tylko-przed",
        OID2,
        "origin/x",
        "ahead 7",
        " ",
        "",
        "",
    ]);
    record(["(HEAD detached at 6178079)", OID1, "", "", " ", "", ""]);
    record([
        "refs/remotes/origin/HEAD",
        OID1,
        "",
        "",
        " ",
        "",
        "refs/remotes/origin/main",
    ]);
    record(["refs/remotes/origin/main", OID1, "", "", " ", "", ""]);
    record(["refs/tags/v1", OID1, "", "", " ", "", ""]);

    let b = parse_branches(&data);
    assert_eq!(b.len(), 5);
    assert_eq!(b[0].name, "main");
    assert_eq!(b[0].ref_name, "refs/heads/main");
    assert_eq!(b[0].oid, OID1);
    assert_eq!(b[0].upstream, "origin/main");
    assert_eq!(b[0].ahead, 2);
    assert_eq!(b[0].behind, 5);
    assert!(b[0].current);
    assert!(!b[0].remote);
    assert_eq!(b[0].worktree_path, "/home/ja/projekt");
    assert_eq!(b[1].name, "funkcja/żółw");
    assert!(!b[1].current);
    assert_eq!(b[1].worktree_path, "/home/ja/wt/żółw");
    assert!(b[2].upstream_gone);
    assert_eq!(b[3].ahead, 7);
    assert_eq!(b[3].behind, 0);
    assert_eq!(b[4].name, "origin/main");
    assert!(b[4].remote);
    assert!(branch_format().contains("%(refname)"));
}

#[test]
fn branches_malformed() {
    assert!(parse_branches(b"").is_empty());
    assert!(parse_branches(b"main\nfeature\n").is_empty());
    assert!(parse_branches(&z(&["refs/heads/cut", "abc"])).is_empty()); // truncated record
    assert!(parse_branches(&z(&["refs/heads/", "a", "", "", "", "", ""])).is_empty());
    assert_eq!(
        parse_branches(&z(&[
            "refs/heads/a",
            "a",
            "",
            "ahead x, behind",
            "*",
            "",
            ""
        ]))
        .len(),
        1
    );
    assert_eq!(parse_branches(b"\xff\x00\x00\x00\x00\x00\x00\x00").len(), 0);
}

// ---- gh ----------------------------------------------------------------------------------------

#[test]
fn pull_request_url() {
    let rows: [(&str, &str, &str); 9] = [
        (
            "plain",
            "https://github.com/ja/projekt/pull/42\n",
            "https://github.com/ja/projekt/pull/42",
        ),
        (
            "with progress",
            "\nCreating pull request for funkcja into main in ja/projekt\n\nhttps://github.com/ja/projekt/pull/7\n",
            "https://github.com/ja/projekt/pull/7",
        ),
        (
            "already exists",
            "a pull request for branch \"x\" into branch \"main\" already exists:\nhttps://github.com/o/r/pull/5",
            "https://github.com/o/r/pull/5",
        ),
        (
            "enterprise",
            "https://git.firma.pl/zespół/repo/pull/1234",
            "https://git.firma.pl/zespół/repo/pull/1234",
        ),
        (
            "last of two",
            "https://github.com/a/b/pull/1 then https://github.com/a/b/pull/2",
            "https://github.com/a/b/pull/2",
        ),
        ("issue, not a pull", "https://github.com/a/b/issues/3", ""),
        (
            "CRLF (Windows)",
            "Creating pull request\r\n\r\nhttps://github.com/ja/projekt/pull/8\r\n",
            "https://github.com/ja/projekt/pull/8",
        ),
        ("none", "GraphQL: Head sha can't be blank", ""),
        ("empty", "", ""),
    ];
    for (name, output, url) in rows {
        assert_eq!(parse_pull_request_url(output), url, "{name}");
    }
}

// ---- rules -------------------------------------------------------------------------------------

#[test]
fn branch_names() {
    let rows: [(&str, &str, bool); 27] = [
        ("simple", "main", true),
        ("slashes", "funkcja/nowa-rzecz", true),
        ("polish", "poprawka/zażółć-gęślą", true),
        ("remote style", "origin/main", true),
        ("dots inside", "v1.2.3", true),
        ("empty", "", false),
        ("leading dash", "-f", false),
        ("space", "moja gałąź", false),
        ("double dot", "a..b", false),
        ("at brace", "a@{1}", false),
        ("at alone", "@", false),
        ("HEAD", "HEAD", false),
        ("tilde", "a~1", false),
        ("caret", "a^", false),
        ("colon", "a:b", false),
        ("question", "a?", false),
        ("star", "a*", false),
        ("bracket", "a[b", false),
        ("backslash", "a\\b", false),
        ("control", "a\tb", false),
        ("newline", "a\nb", false),
        ("trailing slash", "a/", false),
        ("leading slash", "/a", false),
        ("double slash", "a//b", false),
        ("trailing dot", "a.", false),
        ("dot component", "a/.b", false),
        ("lock", "a/b.lock", false),
    ];
    for (row, name, valid) in rows {
        assert_eq!(is_valid_branch_name(name), valid, "{row}");
    }
}

#[test]
fn checkpoint_ids() {
    let too_long = "a".repeat(201);
    let rows: [(&str, &str, bool); 11] = [
        ("hex", "0123456789abcdef0123456789abcdef", true),
        ("thread and turn", "thread-7/turn_12", true),
        ("empty", "", false),
        ("dot", "a.b", false),
        ("dotdot", "..", false),
        ("space", "a b", false),
        ("polish", "żółw", false),
        ("slash edges", "/a/", false),
        ("double slash", "a//b", false),
        ("too long", &too_long, false),
        ("ref chars", "a~1", false),
    ];
    for (row, id, valid) in rows {
        assert_eq!(is_valid_checkpoint_id(id), valid, "{row}");
    }
}

#[test]
fn safe_paths() {
    let rows: [(&str, &str, bool); 26] = [
        ("file", "a.txt", true),
        ("nested", "new/deep/nowy plik ś.txt", true),
        ("dot file", ".gitignore", true),
        ("dotted name", "a/..b/c", true),
        ("newline", "line\nbreak", true),
        ("empty", "", false),
        ("absolute", "/etc/passwd", false),
        ("parent", "../outside", false),
        ("parent inside", "a/../../b", false),
        ("dot", "./a", false),
        ("git folder", ".git/config", false),
        ("git folder any case", "sub/.GIT/hooks/x", false),
        ("backslash", "a\\b", false),
        ("drive", "C:/Windows", false),
        ("drive, backslash", "C:\\Windows", false),
        ("drive-relative", "c:plik", false),
        ("UNC", "//serwer/udział/plik", false),
        ("git folder with a dot (NTFS)", ".git./config", false),
        ("git folder with a space (NTFS)", "a/.GIT /hooks/x", false),
        ("git folder's short name", "GIT~1/config", false),
        ("short name of another folder", "git~2/plik", true),
        ("gitignore", "a/.gitignore", true),
        ("dots in a name", "wersja 1.2./plik", true),
        ("double slash", "a//b", false),
        ("trailing slash", "a/", false),
        ("NUL", "a\0b", false),
    ];
    for (row, path, safe) in rows {
        assert_eq!(is_safe_relative_path(path), safe, "{row}");
    }
}

#[test]
fn binary() {
    assert!(!looks_binary(b""));
    assert!(!looks_binary("zażółć gęślą jaźń\n".as_bytes()));
    assert!(looks_binary(b"PNG\0\0data"));
    // git looks at the first 8000 bytes only.
    let mut late = vec![b'a'; 9000];
    late[8500] = 0;
    assert!(!looks_binary(&late));
    late[7999] = 0;
    assert!(looks_binary(&late));
}

#[test]
fn subject() {
    let rows: [(&str, &str, &str); 6] = [
        (
            "one line",
            "Poprawka: łączenie bloków",
            "Poprawka: łączenie bloków",
        ),
        ("body", "Tytuł\n\nTreść zmiany.", "Tytuł"),
        (
            "blank first",
            "\n  \n  Właściwy tytuł  \nreszta",
            "Właściwy tytuł",
        ),
        ("crlf", "Tytuł\r\nTreść", "Tytuł"),
        ("empty", "", ""),
        ("blank", " \n\t\n", ""),
    ];
    for (row, message, subject) in rows {
        assert_eq!(subject_of(message), subject, "{row}");
    }
}

#[test]
fn revisions() {
    let too_long = "a".repeat(251);
    let rows: [(&str, &str, bool); 13] = [
        ("HEAD", "HEAD", true),
        ("oid", "1a2b3c4d5e6f", true),
        ("remote branch", "origin/main", true),
        ("parent", "HEAD~1", true),
        ("checkpoint", "refs/brulion/checkpoints/abc", true),
        ("Polish branch", "gałąź/żółw", true),
        ("empty", "", false),
        ("option", "--output=/tmp/x", false),
        ("space", "a b", false),
        ("colon", "HEAD:secret", false),
        ("newline", "a\nb", false),
        ("backslash", "a\\b", false),
        ("too long", &too_long, false),
    ];
    for (row, revision, ok) in rows {
        assert_eq!(is_safe_revision(revision), ok, "{row}");
    }
}

// ---- history, remotes, gh ----------------------------------------------------------------------

#[test]
fn log() {
    assert!(log_format().starts_with("tformat:"));
    let mut data = z(&[
        "1111111111111111111111111111111111111111",
        "2222222222222222222222222222222222222222",
        "Zofia Żółć",
        "zofia@example.com",
        "1700000000",
        "Poprawka: łączenie gałęzi",
        "\n2222222222222222222222222222222222222222",
        "",
        "Jan",
        "jan@example.com",
        "1600000000",
        "Root",
        "\n3333333333333333333333333333333333333333",
        "1111111111111111111111111111111111111111 2222222222222222222222222222222222222222",
        "Ann",
        "ann@example.com",
        "1800000000",
        "Merge branch 'x'",
    ]);
    data.push(b'\n');
    let commits = parse_log(&data);
    assert_eq!(commits.len(), 3);
    assert_eq!(commits[0].oid, "1111111111111111111111111111111111111111");
    assert_eq!(
        commits[0].parents,
        ["2222222222222222222222222222222222222222"]
    );
    assert_eq!(commits[0].author_name, "Zofia Żółć");
    assert_eq!(commits[0].author_email, "zofia@example.com");
    assert_eq!(commits[0].author_time, 1_700_000_000);
    assert_eq!(commits[0].subject, "Poprawka: łączenie gałęzi");
    assert!(commits[1].parents.is_empty());
    assert_eq!(commits[2].parents.len(), 2);
    assert_eq!(commits[2].subject, "Merge branch 'x'");
}

#[test]
fn log_malformed() {
    assert!(parse_log(b"").is_empty());
    assert!(parse_log(b"garbage without nuls").is_empty());
    // Not an id; a truncated record at the end.
    assert!(
        parse_log(&z(&[
            "zzzz",
            "",
            "a",
            "b",
            "1",
            "s",
            "\n4444444444444444444444444444444444444444",
            "",
            "a"
        ]))
        .is_empty()
    );
    // A time that does not read is 0, the rest stays.
    let c = parse_log(&z(&[
        "5555555555555555555555555555555555555555",
        "",
        "a",
        "b",
        "x",
        "s",
    ]));
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].author_time, 0);
}

#[test]
fn stashes() {
    assert!(stash_format().starts_with("tformat:"));
    let mut data = z(&[
        "stash@{0}",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "1700000000",
        "On main: przed zmianą",
        "\nstash@{1}",
        "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        "1600000000",
        "WIP on funkcja/żółw: 1a2b3c4 Coś",
        "\nstash@{x}",
        "cccccccccccccccccccccccccccccccccccccccc",
        "1",
        "broken",
        "\nstash@{2}",
        "dddddddddddddddddddddddddddddddddddddddd",
        "5",
        "autostash",
    ]);
    data.push(b'\n');
    let s = parse_stashes(&data);
    assert_eq!(s.len(), 3);
    assert_eq!(s[0].index, 0);
    assert_eq!(s[0].oid, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    assert_eq!(s[0].time, 1_700_000_000);
    assert_eq!(s[0].message, "On main: przed zmianą");
    assert_eq!(s[0].branch, "main");
    assert_eq!(s[1].index, 1);
    assert_eq!(s[1].branch, "funkcja/żółw");
    assert_eq!(s[2].index, 2);
    assert_eq!(s[2].branch, "");
    assert!(parse_stashes(b"").is_empty());
}

#[test]
fn remotes() {
    let r = parse_remotes(
        b"origin\tgit@github.com:ja/repo.git (fetch)\n\
          origin\tgit@github.com:ja/repo.git (push)\n\
          upstream\thttps://github.com/org/repo.git (fetch)\n\
          upstream\tno-push (push)\r\n\
          local\t/home/ja/kopia zapasowa (fetch)\n\
          broken line\n\
          \tno name (fetch)\n",
    );
    assert_eq!(r.len(), 3);
    assert_eq!(r[0].name, "origin");
    assert_eq!(r[0].fetch_url, "git@github.com:ja/repo.git");
    assert_eq!(r[0].push_url, "git@github.com:ja/repo.git");
    assert_eq!(r[1].push_url, "no-push");
    assert_eq!(r[2].fetch_url, "/home/ja/kopia zapasowa");
    assert_eq!(r[2].push_url, r[2].fetch_url);
}

#[test]
fn remote_urls() {
    let rows: [(&str, &str, &str, &str, &str); 11] = [
        (
            "scp",
            "git@github.com:ja/repo.git",
            "github.com",
            "ja",
            "repo",
        ),
        (
            "https",
            "https://github.com/Org/My.Repo",
            "github.com",
            "Org",
            "My.Repo",
        ),
        (
            "https .git /",
            "https://github.com/org/repo.git/",
            "github.com",
            "org",
            "repo",
        ),
        (
            "token",
            "https://x:ghp_secret@GitHub.com/org/repo",
            "github.com",
            "org",
            "repo",
        ),
        (
            "ssh port",
            "ssh://git@example.org:2222/grupa/podgrupa/repo.git",
            "example.org",
            "grupa/podgrupa",
            "repo",
        ),
        ("git://", "git://github.com/a/b", "github.com", "a", "b"),
        ("local path", "/home/ja/repo", "", "", ""),
        ("relative", "../repo", "", "", ""),
        ("windows", "C:\\repos\\x", "", "", ""),
        ("one part", "https://github.com/repo", "", "", ""),
        ("empty", "", "", "", ""),
    ];
    for (row, url, host, owner, name) in rows {
        let slug = parse_remote_url(url);
        assert_eq!(slug.host, host, "{row}");
        assert_eq!(slug.owner, owner, "{row}");
        assert_eq!(slug.name, name, "{row}");
    }
}

fn remote(name: &str, fetch: &str, push: &str) -> Remote {
    Remote {
        name: name.to_owned(),
        fetch_url: fetch.to_owned(),
        push_url: push.to_owned(),
    }
}

#[test]
fn fork_targets() {
    let fork = [
        remote(
            "origin",
            "git@github.com:ja/repo.git",
            "git@github.com:ja/repo.git",
        ),
        remote(
            "upstream",
            "https://github.com/org/repo.git",
            "https://github.com/org/repo.git",
        ),
    ];
    let t = fork_target(&fork, "", "funkcja/żółw");
    assert_eq!(t.repo, "org/repo");
    assert_eq!(t.head, "ja:funkcja/żółw");
    // Pushed to upstream itself: no fork.
    let t = fork_target(&fork, "upstream", "x");
    assert!(t.repo.is_empty() && t.head.is_empty());
    // No upstream remote, or the same repository under two names, or another host.
    assert!(fork_target(&fork[..1], "", "x").repo.is_empty());
    let same = [
        fork[0].clone(),
        remote(
            "upstream",
            "https://github.com/JA/repo",
            "https://github.com/JA/repo",
        ),
    ];
    assert!(fork_target(&same, "", "x").repo.is_empty());
    let other_host = [
        fork[0].clone(),
        remote("upstream", "https://gitlab.com/org/repo", ""),
    ];
    assert!(fork_target(&other_host, "", "x").repo.is_empty());
    // GitHub Enterprise: the host before the repository.
    let enterprise = [
        remote(
            "origin",
            "git@ghe.example.com:ja/repo.git",
            "git@ghe.example.com:ja/repo.git",
        ),
        remote("upstream", "https://ghe.example.com/org/repo", ""),
    ];
    let t = fork_target(&enterprise, "origin", "x");
    assert_eq!(t.repo, "ghe.example.com/org/repo");
    assert_eq!(t.head, "ja:x");
    assert!(fork_target(&fork, "", "").repo.is_empty());
}

#[test]
fn pull_request_view() {
    let rows: [(&str, &str, i32, &str); 8] = [
        (
            "open",
            r#"{"number":17,"url":"https://github.com/ja/repo/pull/17","state":"OPEN","isDraft":false,"title":"Żółw","baseRefName":"main"}"#,
            17,
            "open",
        ),
        (
            "draft",
            r#"{"number":3,"url":"https://github.com/a/b/pull/3","state":"OPEN","isDraft":true}"#,
            3,
            "draft",
        ),
        (
            "merged",
            r#"{"number":4,"url":"https://github.com/a/b/pull/4","state":"MERGED","isDraft":true}"#,
            4,
            "merged",
        ),
        (
            "closed",
            r#"{"number":5,"url":"https://github.com/a/b/pull/5","state":"CLOSED"}"#,
            5,
            "closed",
        ),
        ("no url", r#"{"number":5,"state":"OPEN"}"#, 0, ""),
        (
            "not http",
            r#"{"number":5,"url":"javascript:alert(1)","state":"OPEN"}"#,
            0,
            "",
        ),
        ("garbage", "no pull requests found", 0, ""),
        ("array", "[1,2]", 0, ""),
    ];
    for (row, json, number, state) in rows {
        let pr = parse_pull_request_view(json.as_bytes());
        assert_eq!(pr.number, number, "{row}");
        assert_eq!(pr.state, state, "{row}");
        if pr.number == 17 {
            assert_eq!(pr.title, "Żółw");
            assert_eq!(pr.base_ref_name, "main");
            assert_eq!(pr.url, "https://github.com/ja/repo/pull/17");
        }
    }
}

#[test]
fn repository_names() {
    let rows: [(&str, &str, bool); 10] = [
        ("plain", "notatki", true),
        ("owner", "ja/my-repo.v2_x", true),
        ("empty", "", false),
        ("dot", ".", false),
        ("dots", "ja/..", false),
        ("option", "--public", false),
        ("space", "my repo", false),
        ("Polish", "notatki-żółw", false),
        ("three parts", "a/b/c", false),
        ("empty part", "a/", false),
    ];
    for (row, name, ok) in rows {
        assert_eq!(is_valid_repository_name(name), ok, "{row}");
    }
}

// ---- cloning -----------------------------------------------------------------------------------

#[test]
fn clone_sources() {
    let rows: [(&str, &str, &str, &str, &str, &str, bool); 21] = [
        (
            "owner/name",
            "janusz-bit/brulion",
            "https://github.com/janusz-bit/brulion.git",
            "github.com",
            "janusz-bit/brulion",
            "brulion",
            true,
        ),
        (
            "owner/name.git, spaces",
            "  Org/My.Repo.git ",
            "https://github.com/Org/My.Repo.git",
            "github.com",
            "Org/My.Repo",
            "My.Repo",
            true,
        ),
        (
            "no scheme",
            "github.com/ja/notatki",
            "https://github.com/ja/notatki.git",
            "github.com",
            "ja/notatki",
            "notatki",
            false,
        ),
        (
            "https",
            "https://github.com/ja/repo",
            "https://github.com/ja/repo.git",
            "github.com",
            "ja/repo",
            "repo",
            false,
        ),
        (
            "https .git",
            "https://github.com/ja/repo.git",
            "https://github.com/ja/repo.git",
            "github.com",
            "ja/repo",
            "repo",
            false,
        ),
        (
            "www",
            "https://www.github.com/ja/repo",
            "https://github.com/ja/repo.git",
            "github.com",
            "ja/repo",
            "repo",
            false,
        ),
        (
            "a page: tree",
            "https://github.com/ja/repo/tree/main/src/core",
            "https://github.com/ja/repo.git",
            "github.com",
            "ja/repo",
            "repo",
            false,
        ),
        (
            "a page: pull",
            "https://github.com/ja/repo/pull/12/files?diff=split#x",
            "https://github.com/ja/repo.git",
            "github.com",
            "ja/repo",
            "repo",
            false,
        ),
        (
            "a page: query",
            "https://github.com/ja/repo?tab=readme",
            "https://github.com/ja/repo.git",
            "github.com",
            "ja/repo",
            "repo",
            false,
        ),
        (
            "gitlab subgroups",
            "https://gitlab.com/grupa/podgrupa/projekt",
            "https://gitlab.com/grupa/podgrupa/projekt",
            "gitlab.com",
            "grupa/podgrupa/projekt",
            "projekt",
            false,
        ),
        (
            "gitlab page",
            "https://gitlab.com/grupa/projekt/-/tree/main",
            "https://gitlab.com/grupa/projekt",
            "gitlab.com",
            "grupa/projekt",
            "projekt",
            false,
        ),
        (
            "codeberg page",
            "https://codeberg.org/ja/repo/src/branch/main/README.md",
            "https://codeberg.org/ja/repo",
            "codeberg.org",
            "ja/repo",
            "repo",
            false,
        ),
        (
            "https with a token",
            "https://ja:ghp_x@github.com/ja/repo.git",
            "https://ja:ghp_x@github.com/ja/repo.git",
            "github.com",
            "ja/repo",
            "repo",
            false,
        ),
        (
            "https port",
            "https://git.example.com:8443/zespół/repo.git",
            "https://git.example.com:8443/zesp%C3%B3%C5%82/repo.git",
            "git.example.com",
            "zespół/repo",
            "repo",
            false,
        ),
        (
            "scp",
            "git@github.com:ja/repo.git",
            "git@github.com:ja/repo.git",
            "github.com",
            "ja/repo",
            "repo",
            false,
        ),
        (
            "scp without user",
            "example.org:team/tool",
            "example.org:team/tool",
            "example.org",
            "team/tool",
            "tool",
            false,
        ),
        (
            "ssh url",
            "ssh://git@github.com/ja/repo.git",
            "ssh://git@github.com/ja/repo.git",
            "github.com",
            "ja/repo",
            "repo",
            false,
        ),
        (
            "ssh port",
            "ssh://git@host.example:2222/a/b.git",
            "ssh://git@host.example:2222/a/b.git",
            "host.example",
            "a/b",
            "b",
            false,
        ),
        (
            "Polish name",
            "https://gitlab.com/ja/żółć",
            "https://gitlab.com/ja/%C5%BC%C3%B3%C5%82%C4%87",
            "gitlab.com",
            "ja/żółć",
            "żółć",
            false,
        ),
        (
            "percent-encoded",
            "https://gitlab.com/ja/%C5%BC%C3%B3%C5%82%C4%87",
            "https://gitlab.com/ja/%C5%BC%C3%B3%C5%82%C4%87",
            "gitlab.com",
            "ja/żółć",
            "żółć",
            false,
        ),
        // (Not a C++ row: a repository on this computer.)
        (
            "local",
            "/srv/git//kopia/../repo.git/",
            "/srv/git/repo.git",
            "",
            "",
            "repo",
            false,
        ),
    ];
    for (row, text, url, host, path, name, shorthand) in rows {
        let s = parse_clone_source(text);
        assert!(s.is_valid(), "{row}: {}", s.error);
        assert_eq!(s.url, url, "{row}");
        assert_eq!(s.host, host, "{row}");
        assert_eq!(s.path, path, "{row}");
        assert_eq!(s.name, name, "{row}");
        assert_eq!(s.shorthand, shorthand, "{row}");
        assert_eq!(s.local, row == "local", "{row}");
        assert!(s.error.is_empty(), "{row}");
        let shown = if s.local {
            s.url.clone()
        } else if s.host == "github.com" {
            s.path.clone()
        } else {
            format!("{}/{}", s.host, s.path)
        };
        assert_eq!(s.display_name(), shown, "{row}");
    }
}

#[test]
fn clone_sources_refused() {
    let rows: [(&str, &str); 18] = [
        ("an option", "--upload-pack=touch /tmp/x"),
        ("an option after spaces", "  -u x"),
        ("ext transport", "ext::sh -c touch% /tmp/pwned"),
        ("fd transport", "fd::17"),
        ("host:: helper", "github.com::ja/repo"),
        ("ftp", "ftp://example.com/a/b"),
        ("owner only", "janusz-bit"),
        ("owner/", "janusz-bit/"),
        ("github owner page", "https://github.com/janusz-bit"),
        ("no path", "https://github.com"),
        ("dot dot", "https://example.com/a/../b"),
        ("scp dot dot", "git@example.com:../../etc"),
        ("a space in the path", "https://example.com/a b/c"),
        ("a newline", "https://github.com/ja/repo\n--upload-pack=x"),
        ("relative path", "../repo"),
        ("words", "zażółć gęślą jaźń"),
        ("bad port", "https://example.com:x/a/b"),
        ("bad host", "https://exa_mple!/a/b"),
    ];
    for (row, text) in rows {
        let s = parse_clone_source(text);
        assert!(!s.is_valid(), "{row}: {}", s.url);
        assert!(!s.error.is_empty(), "{row}");
    }
    assert!(!parse_clone_source("").is_valid());
    assert!(parse_clone_source("   ").error.is_empty()); // (nothing typed: nothing to say)
}

#[test]
fn clone_protocols() {
    let rows: [(&str, &str, bool, &str); 12] = [
        (
            "https → ssh",
            "https://github.com/ja/repo.git",
            true,
            "git@github.com:ja/repo.git",
        ),
        (
            "shorthand → ssh",
            "ja/repo",
            true,
            "git@github.com:ja/repo.git",
        ),
        (
            "shorthand stays https",
            "ja/repo",
            false,
            "https://github.com/ja/repo.git",
        ),
        (
            "scp → https",
            "git@github.com:ja/repo.git",
            false,
            "https://github.com/ja/repo.git",
        ),
        (
            "ssh url → https",
            "ssh://git@gitlab.com/g/s/p.git",
            false,
            "https://gitlab.com/g/s/p.git",
        ),
        (
            "Polish → https",
            "git@gitlab.com:ja/żółć.git",
            false,
            "https://gitlab.com/ja/%C5%BC%C3%B3%C5%82%C4%87.git",
        ),
        (
            "same protocol",
            "git@github.com:ja/repo.git",
            true,
            "git@github.com:ja/repo.git",
        ),
        (
            "custom port",
            "ssh://git@host.example:2222/a/b.git",
            false,
            "",
        ),
        ("https port", "https://host.example:8443/a/b.git", true, ""),
        ("local", "/srv/git/repo.git", true, ""),
        ("git protocol", "git://example.com/a/b.git", true, ""),
        ("garbage", "--x", true, ""),
    ];
    for (row, url, ssh, expected) in rows {
        assert_eq!(clone_url_for_protocol(url, ssh), expected, "{row}");
    }
}

#[test]
fn url_credentials() {
    let rows: [(&str, &str, &str); 6] = [
        (
            "token",
            "https://ja:ghp_tajne@github.com/ja/repo.git",
            "https://github.com/ja/repo.git",
        ),
        (
            "user only",
            "http://ja@example.com/a/b",
            "http://example.com/a/b",
        ),
        (
            "query",
            "https://example.com/a/b.git?token=x#top",
            "https://example.com/a/b.git#top",
        ),
        (
            "plain",
            "https://github.com/ja/repo",
            "https://github.com/ja/repo",
        ),
        (
            "ssh keeps its user",
            "git@github.com:ja/repo.git",
            "git@github.com:ja/repo.git",
        ),
        (
            "ssh url",
            "ssh://git@github.com/ja/repo.git",
            "ssh://git@github.com/ja/repo.git",
        ),
    ];
    for (row, url, expected) in rows {
        assert_eq!(without_url_credentials(url), expected, "{row}");
    }
}

#[test]
fn clone_progress() {
    use CloneStage as S;
    let rows: [(&str, &str, CloneStage, Option<u32>, &str); 11] = [
        ("nothing", "", S::Connecting, None, ""),
        (
            "cloning into",
            "Cloning into 'repo'...\n",
            S::Connecting,
            None,
            "",
        ),
        (
            "enumerating",
            "Cloning into 'repo'...\nremote: Enumerating objects: 1234, done.\n",
            S::Counting,
            None,
            "",
        ),
        (
            "counting",
            "remote: Counting objects:  45% (5/11)\r",
            S::Counting,
            Some(45),
            "",
        ),
        (
            "receiving",
            "remote: Total 1000\nReceiving objects:  12% (120/1000)\rReceiving objects:  45% (450/1000), 12.40 MiB | 3.10 MiB/s\r",
            S::Receiving,
            Some(45),
            "12.40 MiB | 3.10 MiB/s",
        ),
        (
            "received",
            "Receiving objects: 100% (1000/1000), 30.00 MiB | 4.00 MiB/s, done.\n",
            S::Receiving,
            Some(100),
            "30.00 MiB | 4.00 MiB/s",
        ),
        (
            "resolving",
            "Receiving objects: 100% (10/10), done.\nResolving deltas:  30% (3/10)\r",
            S::Resolving,
            Some(30),
            "",
        ),
        (
            "resolved",
            "Resolving deltas: 100% (10/10), done.\n",
            S::Resolving,
            Some(100),
            "",
        ),
        (
            "checkout",
            "Resolving deltas: 100% (10/10), done.\nUpdating files:  71% (500/700)\r",
            S::Checkout,
            Some(71),
            "",
        ),
        (
            "a broken line",
            "Receiving objects:  4",
            S::Receiving,
            None,
            "",
        ),
        ("garbage", "\r\r\n%%%: 999%\n", S::Connecting, None, ""),
    ];
    for (row, err, stage, percent, detail) in rows {
        let p = parse_clone_progress(err);
        assert_eq!(p.stage, stage, "{row}");
        assert_eq!(p.percent, percent, "{row}");
        assert_eq!(p.detail, detail, "{row}");
        assert!(!clone_stage_name(p.stage).is_empty(), "{row}");
    }
}

#[test]
fn authentication_failures() {
    let rows: [(&str, &str, bool); 8] = [
        (
            "publickey",
            "git@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository.",
            true,
        ),
        (
            "host key",
            "Host key verification failed.\nfatal: Could not read from remote repository.",
            true,
        ),
        (
            "no prompt",
            "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
            true,
        ),
        (
            "bad token",
            "remote: Invalid username or password.\nfatal: Authentication failed for 'https://github.com/ja/r.git/'",
            true,
        ),
        (
            "403",
            "fatal: unable to access 'https://x/': The requested URL returned error: 403",
            true,
        ),
        (
            "not found",
            "remote: Repository not found.\nfatal: repository 'https://github.com/ja/nie.git/' not found",
            false,
        ),
        (
            "no host",
            "fatal: unable to access 'https://nie.example/': Could not resolve host: nie.example",
            false,
        ),
        ("empty", "", false),
    ];
    for (row, error, auth) in rows {
        assert_eq!(is_authentication_failure(error), auth, "{row}");
    }
}

#[test]
fn repository_list() {
    let json = r#"[
        {"nameWithOwner":"janusz-bit/brulion","description":"Notatki  w\nMarkdown","url":"https://github.com/janusz-bit/brulion",
         "sshUrl":"git@github.com:janusz-bit/brulion.git","isPrivate":false,"isFork":false,"isArchived":false,
         "updatedAt":"2026-11-26T12:00:00Z"},
        {"nameWithOwner":"janusz-bit/prywatne","description":"","isPrivate":true,"isFork":true,"isArchived":true},
        {"nameWithOwner":"bez-nazwy"},
        {"nameWithOwner":"../../etc/passwd"},
        {"description":"no name"},
        7
    ]"#;
    let list = parse_repository_list(json.as_bytes());
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].name_with_owner, "janusz-bit/brulion");
    assert_eq!(list[0].description, "Notatki w Markdown");
    assert_eq!(list[0].ssh_url, "git@github.com:janusz-bit/brulion.git");
    assert_eq!(list[0].updated_at, "2026-11-26T12:00:00Z");
    assert!(!list[0].is_private);
    assert!(list[1].is_private);
    assert!(list[1].is_fork);
    assert!(list[1].is_archived);
    assert!(parse_repository_list(b"{}").is_empty());
    assert!(parse_repository_list(b"[").is_empty());
    assert!(parse_repository_list(b"").is_empty());
    assert!(repository_list_fields().contains("nameWithOwner"));
}

// ---- patches -----------------------------------------------------------------------------------

/// A file of 20 lines "1" … "20" with lines 3 and 15 changed and a line added after 9.
const PATCH: &str = "diff --git a/plik ż.txt b/plik ż.txt\n\
                     index 1111111..2222222 100644\n\
                     --- a/plik ż.txt\n\
                     +++ b/plik ż.txt\n\
                     @@ -1,6 +1,6 @@ sekcja\n 1\n 2\n-3\n+trzy\n 4\n 5\n 6\n\
                     @@ -7,5 +7,6 @@\n 7\n 8\n 9\n+9½\n 10\n 11\n\
                     @@ -12,7 +13,6 @@\n 12\n 13\n 14\n-15\n 16\n 17\n 18\n";

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|w| w == needle.as_bytes())
}

fn lines(list: &[&str]) -> Vec<Vec<u8>> {
    list.iter().map(|l| l.as_bytes().to_vec()).collect()
}

#[test]
fn patch_hunks() {
    let p = parse_patch(PATCH.as_bytes());
    assert!(!p.binary);
    assert!(p.header.starts_with("diff --git a/plik ż.txt".as_bytes()));
    assert!(p.header.ends_with("+++ b/plik ż.txt\n".as_bytes()));
    assert_eq!(p.hunks.len(), 3);
    let a = &p.hunks[0];
    assert_eq!(
        (a.old_start, a.old_lines, a.new_start, a.new_lines),
        (1, 6, 1, 6)
    );
    assert_eq!(a.section, b"sekcja");
    assert_eq!(a.lines.len(), 7);
    assert_eq!(
        (a.old_first, a.old_last, a.new_first, a.new_last),
        (3, 3, 3, 3)
    );
    // An insertion after line 9: new line 10, before old line 10.
    let b = &p.hunks[1];
    assert_eq!(
        (b.new_first, b.new_last, b.old_first, b.old_last),
        (10, 10, 10, 10)
    );
    // A deletion of old line 15: before new line 16 (15 + the line added above).
    let c = &p.hunks[2];
    assert_eq!(
        (c.old_first, c.old_last, c.new_first, c.new_last),
        (15, 15, 16, 16)
    );
}

#[test]
fn patch_touching() {
    let rows: [(&str, i32, i32, bool, &[usize]); 8] = [
        ("first hunk", 3, 3, true, &[0]),
        ("context only", 5, 6, true, &[]),
        ("insertion", 10, 10, true, &[1]),
        ("all", 1, 30, true, &[0, 1, 2]),
        ("reversed range", 16, 3, true, &[0, 1, 2]),
        ("old side deletion", 15, 15, false, &[2]),
        ("old side insertion point", 10, 11, false, &[1]),
        ("beyond", 40, 50, true, &[]),
    ];
    let p = parse_patch(PATCH.as_bytes());
    for (row, first, last, new_side, hunks) in rows {
        assert_eq!(hunks_touching(&p, first, last, new_side), hunks, "{row}");
    }
}

#[test]
fn patch_of_some_hunks() {
    let p = parse_patch(PATCH.as_bytes());
    // Only the last hunk: its new start as if the insertion before it were not there.
    let last = patch_of(&p, &[2], false);
    assert!(last.starts_with(&p.header));
    assert!(
        contains(&last, "\n@@ -12,7 +12,6 @@\n 12\n"),
        "{}",
        String::from_utf8_lossy(&last)
    );
    assert!(!contains(&last, "trzy"));
    // The first and the last: the first moves nothing (it adds as many lines as it deletes).
    let two = patch_of(&p, &[2, 0, 2], false);
    assert!(contains(&two, "@@ -1,6 +1,6 @@ sekcja\n"));
    assert!(contains(&two, "@@ -12,7 +12,6 @@\n"));
    assert!(!contains(&two, "9½"));
    // The insertion and the deletion: the deletion's new start moves by the inserted line.
    let insertion = patch_of(&p, &[1, 2], false);
    assert!(contains(&insertion, "@@ -7,5 +7,6 @@\n"));
    assert!(contains(&insertion, "@@ -12,7 +13,6 @@\n"));
    // Everything: the patch as git wrote it.
    assert_eq!(patch_of(&p, &[0, 1, 2], false), PATCH.as_bytes());
    assert!(patch_of(&p, &[], false).is_empty());
    assert!(patch_of(&p, &[7], false).is_empty());
}

#[test]
fn patch_of_some_hunks_reversed() {
    let p = parse_patch(PATCH.as_bytes());
    // Reversed onto the new file (all hunks in it): the new starts stay, the old ones move as if
    // only the chosen hunks were taken out.
    let last = patch_of(&p, &[2], true);
    assert!(
        contains(&last, "\n@@ -13,7 +13,6 @@\n"),
        "{}",
        String::from_utf8_lossy(&last)
    );
    let insertion = patch_of(&p, &[1], true);
    assert!(contains(&insertion, "@@ -7,5 +7,6 @@\n"));
    assert_eq!(patch_of(&p, &[0, 1, 2], true), PATCH.as_bytes());
}

// Single lines of a hunk staged (forward) or thrown away (reverse): the changes outside the
// chosen lines left as they are — forward, a deletion not chosen is context and an insertion
// not chosen goes; reversed, the other way round —, the counts made again, a hunk left without
// a change gone.
#[test]
fn patch_of_some_lines() {
    let data = "diff --git a/x b/x\n--- a/x\n+++ b/x\n\
                @@ -1,4 +1,4 @@\n a\n-b\n+B\n-c\n+C\n d\n\
                @@ -10,2 +10,3 @@\n j\n+żółw\n k\n";
    let p = parse_patch(data.as_bytes());
    // The second line's change alone, forward.
    let two = lines_only(&p, 2, 2, 2, 2, false);
    assert_eq!(two.hunks.len(), 1);
    assert_eq!(
        patch_of(&two, &[0], false),
        b"diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,4 +1,4 @@\n a\n-b\n+B\n c\n d\n"
    );
    // Reversed: the other change stays in the file (context), its old line not brought back.
    let two = lines_only(&p, 2, 2, 2, 2, true);
    assert_eq!(
        patch_of(&two, &[0], true),
        b"diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,4 +1,4 @@\n a\n-b\n+B\n C\n d\n"
    );
    // Only an insertion chosen: its hunk alone; a deletion alone.
    let inserted = lines_only(&p, 0, 0, 11, 11, false);
    assert_eq!(inserted.hunks.len(), 1);
    assert_eq!(inserted.hunks[0].lines, lines(&[" j", "+żółw", " k"]));
    let deleted = lines_only(&p, 3, 3, 0, 0, false);
    assert_eq!(deleted.hunks[0].lines, lines(&[" a", " b", "-c", " d"]));
    assert_eq!(deleted.hunks[0].old_lines, 4);
    assert_eq!(deleted.hunks[0].new_lines, 3);
    // git's grouping of one block (-b -c +B +C): each deletion beside its insertion, so a line
    // not chosen keeps its place — forward and reversed, either line chosen.
    let grouped = parse_patch(
        b"diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,4 +1,4 @@\n a\n-b\n-c\n+B\n+C\n d\n",
    );
    assert_eq!(
        lines_only(&grouped, 2, 2, 2, 2, false).hunks[0].lines,
        lines(&[" a", "-b", "+B", " c", " d"])
    );
    assert_eq!(
        lines_only(&grouped, 3, 3, 3, 3, false).hunks[0].lines,
        lines(&[" a", " b", "-c", "+C", " d"])
    );
    assert_eq!(
        lines_only(&grouped, 3, 3, 3, 3, true).hunks[0].lines,
        lines(&[" a", " B", "-c", "+C", " d"])
    );
    assert_eq!(
        lines_only(&grouped, 2, 2, 2, 2, true).hunks[0].lines,
        lines(&[" a", "-b", "+B", " C", " d"])
    );
    // Nothing chosen: nothing.
    assert!(lines_only(&p, 5, 6, 5, 6, false).hunks.is_empty());
    assert!(lines_only(&p, 0, 0, 0, 0, true).hunks.is_empty());
    // "\ No newline" stays with its line, goes with it.
    let eof = parse_patch(
        b"diff --git a/y b/y\n--- a/y\n+++ b/y\n@@ -1,2 +1,2 @@\n a\n-b\n\
          \\ No newline at end of file\n+B\n\\ No newline at end of file\n",
    );
    assert_eq!(
        lines_only(&eof, 0, 0, 2, 2, false).hunks[0].lines,
        lines(&[
            " a",
            " b",
            "\\ No newline at end of file",
            "+B",
            "\\ No newline at end of file"
        ])
    );
}

#[test]
fn patch_no_newline_and_crlf() {
    let data: &[u8] = b"diff --git a/x b/x\n--- a/x\n+++ b/x\n\
                        @@ -1,2 +1,2 @@\n jeden\r\n-dwa\r\n\
                        \\ No newline at end of file\n+dwa!\r\n\
                        \\ No newline at end of file\n";
    let p = parse_patch(data);
    assert_eq!(p.hunks.len(), 1);
    assert_eq!(p.hunks[0].lines.len(), 5);
    assert_eq!(p.hunks[0].lines[0], b" jeden\r");
    assert_eq!(patch_of(&p, &[0], false), data);
    // A pure insertion into an empty file and a deletion of everything.
    let added = parse_patch(
        b"diff --git a/n b/n\nnew file mode 100644\n--- /dev/null\n+++ b/n\n@@ -0,0 +1,2 @@\n+a\n+b\n",
    );
    assert_eq!(added.hunks.len(), 1);
    assert_eq!(added.hunks[0].new_first, 1);
    assert_eq!(added.hunks[0].new_last, 2);
    assert_eq!(added.hunks[0].old_first, 1);
    let deleted = parse_patch(
        b"diff --git a/d b/d\ndeleted file mode 100644\n--- a/d\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-a\n-b\n",
    );
    assert_eq!(deleted.hunks.len(), 1);
    assert_eq!(deleted.hunks[0].old_first, 1);
    assert_eq!(deleted.hunks[0].old_last, 2);
    assert_eq!(deleted.hunks[0].new_first, 1);
}

#[test]
fn patch_malformed() {
    assert!(parse_patch(b"").hunks.is_empty());
    assert!(
        parse_patch(b"garbage\n@@ nonsense @@\n+x\n")
            .hunks
            .is_empty()
    );
    // Counts that do not add up (truncated), then a good hunk.
    let p = parse_patch(
        b"diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,3 +1,3 @@\n a\n-b\n@@ -10,1 +10,1 @@\n-x\n+y\n",
    );
    assert_eq!(p.hunks.len(), 1);
    assert_eq!(p.hunks[0].old_start, 10);
    // A second file is not the first one's.
    let two = parse_patch(
        b"diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n\
          diff --git a/y b/y\n--- a/y\n+++ b/y\n@@ -1 +1 @@\n-c\n+d\n",
    );
    assert_eq!(two.hunks.len(), 1);
    assert_eq!(two.hunks[0].lines[1], b"+b");
    assert!(!two.header.contains(&b'y'));
    // A context line that lost its space (an editor stripped it) still counts.
    let stripped =
        parse_patch(b"diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,3 +1,3 @@\n a\n\n-c\n+d\n");
    assert_eq!(stripped.hunks.len(), 1);
    assert_eq!(stripped.hunks[0].lines[1], b" ");
}

#[test]
fn patch_preview_keeps_truncated_tail_hunk() {
    // A huge single hunk cut cleanly on a line boundary at EOF is dropped by strict parse_patch
    // (required for git apply safety), while parse_patch_preview keeps its collected lines.
    let truncated_single =
        b"diff --git a/big.txt b/big.txt\n--- a/big.txt\n+++ b/big.txt\n@@ -1,5000 +1,5000 @@\n-old 1\n+new 1\n-old 2\n+new 2\n";
    assert!(parse_patch(truncated_single).hunks.is_empty());
    let preview = parse_patch_preview(truncated_single);
    assert_eq!(preview.hunks.len(), 1);
    assert_eq!(preview.hunks[0].lines.len(), 4);
    assert_eq!(preview.hunks[0].lines[0], b"-old 1");
    assert_eq!(preview.hunks[0].lines[3], b"+new 2");

    // Multi-hunk preview keeps complete earlier hunks and the truncated trailing hunk.
    let truncated_multi = concat!(
        "diff --git a/big.txt b/big.txt\n--- a/big.txt\n+++ b/big.txt\n",
        "@@ -1,2 +1,2 @@\n a\n-b\n+B\n",
        "@@ -20,100 +20,100 @@\n-x\n+y\n",
    )
    .as_bytes();
    assert_eq!(parse_patch(truncated_multi).hunks.len(), 1);
    let preview_multi = parse_patch_preview(truncated_multi);
    assert_eq!(preview_multi.hunks.len(), 2);
    assert_eq!(preview_multi.hunks[0].old_start, 1);
    assert_eq!(preview_multi.hunks[1].old_start, 20);
    assert_eq!(
        preview_multi.hunks[1].lines,
        vec![b"-x".to_vec(), b"+y".to_vec()]
    );
}

#[test]
fn patch_binary() {
    let p = parse_patch(
        b"diff --git a/obraz.png b/obraz.png\nindex 1..2 100644\nBinary files a/obraz.png and b/obraz.png differ\n",
    );
    assert!(p.binary);
    assert!(p.hunks.is_empty());
}

#[test]
fn conflict_markers() {
    let rows: [(&str, &str, bool); 10] = [
        (
            "conflict",
            "a\n<<<<<<< HEAD\nb\n=======\nc\n>>>>>>> gałąź\n",
            true,
        ),
        ("only the end", "x\n>>>>>>> theirs", true),
        ("bare marker", "<<<<<<<\n", true),
        ("crlf", "a\r\n<<<<<<<\r\nb\r\n", true),
        ("first line", "<<<<<<< ours\n", true),
        ("indented", "  <<<<<<< HEAD\n", false),
        ("longer marker", "<<<<<<<< eight\n", false),
        ("in text", "a <<<<<<< b\n", false),
        ("separator alone", "=======\n", false),
        ("empty", "", false),
    ];
    for (row, text, markers) in rows {
        assert_eq!(has_conflict_markers(text.as_bytes()), markers, "{row}");
    }
}

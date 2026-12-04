//! Properties over generated input (no C++ counterpart; `tests/qt_oracle.rs` pins the answers):
//! no parser panics on any bytes or text, a well-formed patch is written back as it was read,
//! and what the rules let through never holds what they keep out.

use brulion_gitcli::*;
use proptest::prelude::*;

/// Bytes made mostly of the formats' own pieces.
fn git_bytes() -> impl Strategy<Value = Vec<u8>> {
    let piece = prop_oneof![
        Just(b"\0".to_vec()),
        Just(b" ".to_vec()),
        Just(b"\t".to_vec()),
        Just(b"\n".to_vec()),
        Just(b"\r\n".to_vec()),
        Just(b"1 .M N... 100644 100644 100644 abcd abcd ".to_vec()),
        Just(b"2 R. N... 100644 100644 100644 abcd abcd R100 ".to_vec()),
        Just(b"u UU N... 1 1 1 1 abcd abcd abcd ".to_vec()),
        Just(b"# branch.ab +1 -2".to_vec()),
        Just(b":100644 100644 abcd abcd R9".to_vec()),
        Just(b"refs/heads/".to_vec()),
        Just(b"worktree ".to_vec()),
        Just(b"stash@{".to_vec()),
        Just(b"@@ -1,2 +1,3 @@".to_vec()),
        Just(b"diff --git ".to_vec()),
        Just(b"\\ No newline".to_vec()),
        Just(b"-".to_vec()),
        Just(b"+".to_vec()),
        Just("żółw".as_bytes().to_vec()),
        Just(b"\xff\xc5\xe2\x82".to_vec()),
        prop::collection::vec(any::<u8>(), 0..6),
    ];
    prop::collection::vec(piece, 0..40).prop_map(|p| p.concat())
}

/// A well-formed unified diff of one file: hunks with counts that add up.
fn well_formed_patch() -> impl Strategy<Value = Vec<u8>> {
    let line = prop_oneof![
        Just(" kontekst".to_owned()),
        Just("-usunięta".to_owned()),
        Just("+dodana".to_owned()),
        Just(" ".to_owned()),
    ];
    let hunk = (1i32..50, 1i32..50, prop::collection::vec(line, 1..8));
    prop::collection::vec(hunk, 1..5).prop_map(|hunks| {
        let mut out = b"diff --git a/p b/p\n--- a/p\n+++ b/p\n".to_vec();
        for (old_start, new_start, lines) in hunks {
            let old = lines.iter().filter(|l| !l.starts_with('+')).count();
            let new = lines.iter().filter(|l| !l.starts_with('-')).count();
            out.extend(format!("@@ -{old_start},{old} +{new_start},{new} @@\n").bytes());
            for l in lines {
                out.extend(l.bytes());
                out.push(b'\n');
            }
        }
        out
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, ..ProptestConfig::default() })]

    #[test]
    fn byte_parsers_never_panic(data in prop_oneof![git_bytes(), prop::collection::vec(any::<u8>(), 0..200)]) {
        let _ = parse_status(&data);
        let _ = parse_diff(&data);
        let _ = parse_worktrees(&data);
        let branches = parse_branches(&data);
        let _ = picker_branches(&branches, "origin/main");
        let _ = parse_log(&data);
        let _ = parse_stashes(&data);
        let remotes = parse_remotes(&data);
        let _ = fork_target(&remotes, "", "x");
        let _ = parse_pull_request_view(&data);
        let _ = parse_repository_list(&data);
        let _ = has_conflict_markers(&data);
        let _ = looks_binary(&data);
        let p = parse_patch(&data);
        let all: Vec<usize> = (0..p.hunks.len()).collect();
        let _ = patch_of(&p, &all, false);
        let _ = patch_of(&p, &all, true);
        let _ = hunks_touching(&p, i32::MIN, i32::MAX, true);
        let _ = lines_only(&p, 1, i32::MAX, 0, 0, false);
        let _ = lines_only(&p, 0, 0, i32::MIN, i32::MAX, true);
    }

    #[test]
    fn text_functions_never_panic(t in "\\PC{0,80}|[ -~żŻ😀ſK\\u{a0}\\t\\n\\r]{0,80}") {
        let _ = parse_clone_source(&t);
        let _ = clone_url_for_protocol(&t, true);
        let _ = clone_url_for_protocol(&t, false);
        let _ = without_url_credentials(&t);
        let _ = parse_clone_progress(&t);
        let _ = is_authentication_failure(&t);
        let _ = parse_remote_url(&t);
        let _ = parse_pull_request_url(&t);
        let _ = subject_of(&t);
    }

    #[test]
    fn a_patch_is_written_back_as_read(data in well_formed_patch()) {
        let p = parse_patch(&data);
        let all: Vec<usize> = (0..p.hunks.len()).collect();
        prop_assert_eq!(&patch_of(&p, &all, false), &data);
        prop_assert_eq!(&patch_of(&p, &all, true), &data);
        // Every line chosen: the hunks as they were.
        let whole = lines_only(&p, 1, i32::MAX, 1, i32::MAX, false);
        prop_assert_eq!(whole.hunks.len(), p.hunks.iter().filter(|h| h.lines.iter().any(|l| l[0] != b' ')).count());
    }

    #[test]
    fn safe_paths_hold_nothing_kept_out(t in "[a-zA-Z.~ /\\\\:żG1\\x00]{0,24}") {
        if is_safe_relative_path(&t) {
            prop_assert!(!t.starts_with('/') && !t.contains('\\') && !t.contains('\0'));
            for part in t.split('/') {
                let name = part.trim_end_matches(['.', ' ']).to_ascii_lowercase();
                prop_assert!(!part.is_empty() && part != "." && part != "..");
                prop_assert!(name != ".git" && name != "git~1");
            }
        }
        if is_safe_revision(&t) {
            prop_assert!(!t.starts_with('-') && !t.contains(' ') && !t.contains(':'));
        }
        if is_valid_branch_name(&t) {
            prop_assert!(!t.contains("..") && !t.contains("//") && !t.ends_with('/'));
        }
    }

    #[test]
    fn clone_addresses_are_no_options(t in "[ -~żŻ]{0,60}") {
        let s = parse_clone_source(&t);
        if s.is_valid() {
            prop_assert!(!s.url.starts_with('-'));
            prop_assert!(s.error.is_empty());
            // scp-like: never "host::" (a transport helper) or "host:/".
            if !s.local && !s.url.contains("://") {
                let after = s.url.split_once(':').map(|(_, rest)| rest).unwrap_or_default();
                prop_assert!(!after.is_empty() && !after.starts_with(':') && !after.starts_with('/'));
            }
        }
    }
}

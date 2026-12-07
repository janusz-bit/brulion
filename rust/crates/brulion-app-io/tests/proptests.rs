//! Property-based tests for pure functions and state machines in `brulion-app-io`.

use std::collections::HashSet;

use brulion_app_io::{
    MergeViewHunk, PickCollector, append_imported_journal, clean_target_folder, fuzzy_match,
    fuzzy_rank_list, merge_hunks_for_view, merge_stignore, pick_merge_base, same_nextcloud_account,
    select_export_files, stignore_state,
};
use brulion_sync::merge::merge3;
use brulion_sync::syncthing::stignore_template;
use brulion_vault::types::FileStat;
use proptest::prelude::*;

fn line_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec("[a-z0-9 ąćęłńóśźż]{1,16}", 0..8).prop_map(|lines| lines.join("\n"))
}

proptest! {
    #[test]
    fn merge_hunks_identical_sides_reconstruct_cleanly(
        lines in prop::collection::vec("[a-z0-9 ąćęłńóśźż]{1,16}", 0..10),
        trailing_nl in prop::bool::ANY,
    ) {
        let mut text = lines.join("\n");
        if trailing_nl && !lines.is_empty() {
            text.push('\n');
        }
        let merged = merge3(&text, &text, &text);
        let hunks = merge_hunks_for_view(&merged, &text, &text);
        let has_conflict = hunks
            .iter()
            .any(|h| matches!(h, MergeViewHunk::Conflict { .. }));
        prop_assert!(!has_conflict);
        let rebuilt: String = hunks
            .iter()
            .map(|h| match h {
                MergeViewHunk::Same { text, .. } => text.as_str(),
                MergeViewHunk::Conflict { ours, .. } => ours.as_str(),
            })
            .collect();
        prop_assert_eq!(rebuilt, text);
    }

    #[test]
    fn merge_hunks_never_lose_chosen_side_on_arbitrary_three_way(
        base in line_strategy(),
        ours in line_strategy(),
        theirs in line_strategy(),
    ) {
        let merged = merge3(&base, &ours, &theirs);
        let hunks = merge_hunks_for_view(&merged, &ours, &theirs);
        let picking_ours: String = hunks
            .iter()
            .map(|h| match h {
                MergeViewHunk::Same { text, .. } => text.as_str(),
                MergeViewHunk::Conflict { ours, .. } => ours.as_str(),
            })
            .collect();
        if merged.clean {
            let has_conflict = hunks
                .iter()
                .any(|h| matches!(h, MergeViewHunk::Conflict { .. }));
            prop_assert!(!has_conflict);
            prop_assert_eq!(picking_ours, merged.text);
        }
        for hunk in &hunks {
            if let MergeViewHunk::Same { text, lines } = hunk {
                prop_assert!(!text.is_empty());
                prop_assert!(*lines > 0);
            }
        }
    }

    #[test]
    fn pick_merge_base_in_bounds_and_rejects_empty(
        candidates in prop::collection::vec(line_strategy(), 0..8),
        ours in line_strategy(),
        theirs in line_strategy(),
    ) {
        let picked = pick_merge_base(&candidates, &ours, &theirs);
        if let Some(idx) = picked {
            prop_assert!(idx < candidates.len());
            let chosen = candidates[idx].trim();
            prop_assert!(!chosen.is_empty());
        }
    }

    #[test]
    fn append_imported_journal_preserves_bom_and_both_bodies(
        has_bom in prop::bool::ANY,
        existing_body in "[a-zA-Z0-9ąćęłńóśźż][a-zA-Z0-9 ąćęłńóśźż\\-]{0,39}",
        imported_body in "[a-zA-Z0-9ąćęłńóśźż][a-zA-Z0-9 ąćęłńóśźż\\-]{0,39}",
        source in "[A-Za-z ]{1,12}",
    ) {
        let mut existing = Vec::new();
        if has_bom {
            existing.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        }
        existing.extend_from_slice(existing_body.as_bytes());
        let out = append_imported_journal(&existing, imported_body.as_bytes(), &source);
        let out_has_bom = out.starts_with(&[0xEF, 0xBB, 0xBF]);
        prop_assert_eq!(out_has_bom, has_bom);
        let text = String::from_utf8(out.clone()).expect("utf8 output");
        let existing_trimmed = existing_body.trim();
        let imported_trimmed = imported_body.trim();
        prop_assert!(text.contains(existing_trimmed));
        prop_assert!(text.contains(imported_trimmed));
        let out2 = append_imported_journal(&out, imported_body.as_bytes(), &source);
        prop_assert_eq!(out2, out);
    }

    #[test]
    fn clean_target_folder_is_idempotent_and_safe(raw in "[a-zA-Z0-9 /\\\\._ąćęłńóśźż\\-]{0,60}") {
        if let Some(cleaned) = clean_target_folder(&raw) {
            prop_assert!(!cleaned.starts_with('/'));
            prop_assert!(!cleaned.ends_with('/'));
            prop_assert!(!cleaned.contains('\\'));
            let has_dotdot = cleaned.split('/').any(|s| s == "..");
            prop_assert!(!has_dotdot);
            let again = clean_target_folder(&cleaned);
            prop_assert_eq!(again.as_deref(), Some(cleaned.as_str()));
        }
    }

    #[test]
    fn select_export_files_counts_and_unique_paths(
        names in prop::collection::vec("[a-z]{1,8}", 1..12),
    ) {
        let mut unique = HashSet::new();
        let mut stats = Vec::new();
        for name in names {
            let path = format!("Folder/{name}.md");
            if unique.insert(path.clone()) {
                stats.push(FileStat::new(path, false, 10, 0));
            }
        }
        let vault_sel = select_export_files::<fn(&str) -> Vec<String>>(&stats, "vault", "", "", None);
        prop_assert_eq!(vault_sel.pages, stats.len());
        prop_assert_eq!(vault_sel.paths.len(), stats.len());

        let folder_sel =
            select_export_files::<fn(&str) -> Vec<String>>(&stats, "folder", "Folder", "", None);
        prop_assert_eq!(folder_sel.paths.len(), stats.len());

        let first = stats[0].path.clone();
        let page_sel =
            select_export_files::<fn(&str) -> Vec<String>>(&stats, "page", "", &first, None);
        prop_assert_eq!(page_sel.pages, 1);
        prop_assert_eq!(page_sel.paths, vec![first]);
    }

    #[test]
    fn stignore_merge_converges_and_is_idempotent(
        own_rules in prop::collection::vec("/[a-zA-Z0-9._\\-]{1,12}", 0..6),
        use_crlf in prop::bool::ANY,
    ) {
        let rec = stignore_template();
        let eol = if use_crlf { "\r\n" } else { "\n" };
        let existing = if own_rules.is_empty() {
            String::new()
        } else {
            let mut s = own_rules.join(eol);
            s.push_str(eol);
            s
        };
        let merged = merge_stignore(&existing, &rec);
        let state = stignore_state(&merged, true, &rec);
        prop_assert_eq!(state, "current");
        let again = merge_stignore(&merged, &rec);
        prop_assert_eq!(again, merged.clone());
        for rule in &own_rules {
            prop_assert!(merged.contains(rule.as_str()));
        }
        if use_crlf && !own_rules.is_empty() {
            let bare_lf = merged
                .as_bytes()
                .windows(2)
                .any(|w| w[0] != b'\r' && w[1] == b'\n');
            prop_assert!(!bare_lf);
        }
    }

    #[test]
    fn pick_collector_respects_per_file_and_total_limits(
        sizes in prop::collection::vec(0u64..4096, 0..16),
        max_file in 100i64..2048,
        max_total in 200i64..4096,
    ) {
        let mut collector = PickCollector::new(max_file, max_total);
        for (i, size) in sizes.iter().enumerate() {
            let name = format!("f{i}.md");
            if let Some(idx) = collector.accept(*size, &name) {
                collector.ready_with(idx, vec![b'x'; *size as usize]);
            }
        }
        collector.closed(sizes.len());
        prop_assert!(collector.finished());
        let picked = collector.take_result().expect("finished collector yields files");
        prop_assert_eq!(picked.len(), sizes.len());
        let mut total_accepted: i64 = 0;
        for f in &picked {
            if !f.too_large && !f.over_total {
                prop_assert!(f.size <= max_file);
                total_accepted += f.size;
            }
        }
        prop_assert!(total_accepted <= max_total);
    }

    #[test]
    fn fuzzy_rank_list_invariants(
        items in prop::collection::vec("[a-zA-Z0-9 /ąćęłńóśźż]{1,24}", 0..20),
        query in "[a-zA-Z0-9]{0,6}",
        limit in 0usize..15,
    ) {
        let ranked = fuzzy_rank_list(&query, &items, limit, &[]);
        if limit > 0 {
            prop_assert!(ranked.len() <= limit);
        }
        prop_assert!(ranked.len() <= items.len());
        let mut seen = HashSet::new();
        for pair in ranked.windows(2) {
            prop_assert!(pair[0].score >= pair[1].score);
        }
        for r in &ranked {
            prop_assert!(r.index < items.len());
            prop_assert!(seen.insert(r.index));
            if !query.is_empty() {
                let m = fuzzy_match(&query, &items[r.index]);
                prop_assert!(m.score > 0);
            }
        }
    }

    #[test]
    fn same_nextcloud_account_symmetric_and_reflexive(
        host_a in "[a-z]{2,10}\\.[a-z]{2,4}",
        host_b in "[a-z]{2,10}\\.[a-z]{2,4}",
        user_a in "[a-z]{1,8}",
        user_b in "[a-z]{1,8}",
    ) {
        let url_a = format!("https://{host_a}");
        let url_b = format!("https://{host_b}");
        prop_assert!(same_nextcloud_account(&url_a, &user_a, &url_a, &user_a));
        let ab = same_nextcloud_account(&url_a, &user_a, &url_b, &user_b);
        let ba = same_nextcloud_account(&url_b, &user_b, &url_a, &user_a);
        prop_assert_eq!(ab, ba);
    }
}

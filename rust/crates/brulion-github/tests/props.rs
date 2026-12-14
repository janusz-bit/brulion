//! Properties over generated input (no C++ counterpart): no parser panics on any text, what the
//! rules let through never holds what they keep out, and the transformations round-trip.

use brulion_github::*;
use proptest::prelude::*;

/// Text made mostly of an address's own pieces.
fn address_text() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        Just("https://".to_owned()),
        Just("http://".to_owned()),
        Just("ssh://git@".to_owned()),
        Just("git@".to_owned()),
        Just("github.com".to_owned()),
        Just("www.github.com".to_owned()),
        Just("raw.githubusercontent.com".to_owned()),
        Just("codeberg.org".to_owned()),
        Just("gitlab.com".to_owned()),
        Just("/".to_owned()),
        Just(":".to_owned()),
        Just("jan".to_owned()),
        Just("notatki".to_owned()),
        Just(".git".to_owned()),
        Just("/tree/".to_owned()),
        Just("/blob/".to_owned()),
        Just("/-/".to_owned()),
        Just("/src/branch/".to_owned()),
        Just("main".to_owned()),
        Just("?x=1".to_owned()),
        Just("#f".to_owned()),
        Just(" ".to_owned()),
        Just("\n".to_owned()),
        Just("..".to_owned()),
        Just("-".to_owned()),
        Just("Zażółć gęślą".to_owned()),
        Just("%C5%BC".to_owned()),
        Just("%zz".to_owned()),
        Just("@".to_owned()),
        "[a-zA-Z0-9._-]{0,6}",
    ];
    prop::collection::vec(piece, 0..14).prop_map(|p| p.concat())
}

proptest! {
    #[test]
    fn addresses_name_what_github_accepts(text in address_text()) {
        if let Some(address) = parse_repo_address(&text) {
            prop_assert!(is_valid_owner(&address.owner));
            prop_assert!(is_valid_repo_name(&address.name));
            prop_assert!(!address.file || !address.ref_path.is_empty());
        }
        if let Some(repo) = parse_hosted_address(&text) {
            prop_assert!(!repo.repo.name.is_empty());
            prop_assert!(repo.repo.name != "." && repo.repo.name != "..");
            prop_assert!(
                !repo.file || repo.kind == Some(HostKind::GitLab) || !repo.ref_path.is_empty()
            );
        }
    }

    #[test]
    fn nothing_panics_on_any_text(text in ".*") {
        let _ = parse_repo_address(&text);
        let _ = parse_hosted_address(&text);
        let _ = normalize_folder(&text);
        let _ = is_valid_branch_name(&text);
        let _ = is_valid_owner(&text);
        let _ = is_valid_repo_name(&text);
        let _ = is_notebook_path(&text);
        let _ = short_sha(&text);
        let _ = is_sha(&text);
        let _ = encode_path(&text);
    }

    #[test]
    fn folders_are_normalised_once(text in "[a-zA-Z0-9ąęłóżź/. \\\\\t]{0,24}") {
        if let Some(folder) = normalize_folder(&text) {
            prop_assert_eq!(normalize_folder(&folder), Some(folder.clone()));
            prop_assert!(!folder.starts_with('/') && !folder.ends_with('/') && !folder.contains("//"));
            prop_assert!(!folder.split('/').any(|s| s == "." || s == ".."));
        }
    }

    #[test]
    fn encoded_paths_decode_back(text in "[a-zA-Z0-9ąęłóżź/ #?%.+-]{0,24}") {
        let encoded = encode_path(&text);
        prop_assert!(encoded.is_ascii());
        prop_assert!(!encoded.contains(' ') && !encoded.contains('#') && !encoded.contains('?'));
        prop_assert_eq!(brulion_qt::percent_decoded(&encoded), text);
    }

    #[test]
    fn a_split_ref_path_joins_back(
        segments in prop::collection::vec("[a-z0-9]{1,4}", 1..6),
        branches in prop::collection::vec(prop::collection::vec("[a-z0-9]{1,4}", 1..4), 0..4),
    ) {
        let branches: Vec<String> = branches.iter().map(|b| b.join("/")).collect();
        let (branch, folder) = split_ref_path(&segments, &branches, false);
        let joined = if folder.is_empty() { branch.clone() } else { format!("{branch}/{folder}") };
        prop_assert_eq!(joined, segments.join("/"));
        // The branch is whole segments, the longest of the known ones that fits.
        let longest = branches
            .iter()
            .filter(|b| {
                let parts: Vec<&str> = b.split('/').collect();
                parts.len() <= segments.len() && parts.iter().zip(&segments).all(|(p, s)| p == s)
            })
            .map(|b| b.split('/').count())
            .max()
            .unwrap_or(1);
        prop_assert_eq!(branch.split('/').count(), longest);
    }

    #[test]
    fn blob_ids_are_git_ids(bytes in prop::collection::vec(any::<u8>(), 0..200)) {
        let sha = blob_sha(&bytes);
        prop_assert!(is_sha(&sha));
        prop_assert_eq!(sha.clone(), sha.to_lowercase());
        prop_assert_eq!(short_sha(&sha.to_uppercase()), sha[..7].to_owned());
        prop_assert_eq!(blob_sha(&bytes), sha);
    }

    #[test]
    fn answers_are_always_explained(
        status in -1i32..700,
        body in prop::collection::vec(any::<u8>(), 0..64),
        timed_out in any::<bool>(),
        remaining in prop::option::of("[0-9a-z]{0,4}"),
        retry in prop::option::of("[0-9a-z-]{0,4}"),
    ) {
        let mut reply = Reply::new(status, body);
        reply.timed_out = timed_out;
        if let Some(remaining) = remaining {
            reply = reply.with_header("x-ratelimit-remaining", &remaining);
        }
        if let Some(retry) = retry {
            reply = reply.with_header("Retry-After", &retry);
        }
        let error = GitHubClient::error_of(&reply);
        prop_assert!(error.is_error());
        prop_assert_eq!(error.code == ErrorCode::Cancelled, status == -1);
        if error.code == ErrorCode::RateLimited {
            prop_assert!(error.retry_after_seconds >= -1);
        }
        prop_assert!(!error_code_name(error.code).is_empty());
    }

    #[test]
    fn notebook_paths_are_never_hidden(path in "[a-zA-Z0-9./\\\\ -]{0,20}") {
        if is_notebook_path(&path) && !is_notebook_data_file(&path) {
            prop_assert!(!path.contains('\\'));
            prop_assert!(!path.split('/').any(|s| s.is_empty() || s.starts_with('.')));
        }
    }

    /// Of a settings folder only the notebook's own files are the notebook's: the two settings
    /// files and `.md` files right in the comments folder — whatever else a tree names there.
    #[test]
    fn only_the_notebooks_own_files_of_a_settings_folder(
        prefix in "(|a/|\\./|/)",
        folder in "(\\.brulion|\\.Brulion|\\.BRULION|BRULIO~1)",
        rest in "(/|\\\\)(comments/|Comments/|comments|chats/|dictionary\\.txt|config\\.json|\\.\\./)?[a-zA-Z0-9./\\\\ ~ąż-]{0,10}(\\.md|\\.MD|\\.txt)?",
    ) {
        let path = format!("{prefix}{folder}{rest}");
        if is_notebook_path(&path) {
            prop_assert!(is_notebook_data_file(&path), "{}", path);
            let comment = path
                .strip_prefix(".brulion/comments/")
                .and_then(|name| name.strip_suffix(".md"));
            match comment {
                Some(name) => {
                    prop_assert!(!name.is_empty() && !name.starts_with('.'), "{}", path);
                    prop_assert!(!name.contains('/') && !name.contains('\\'), "{}", path);
                }
                None => prop_assert!(
                    path == ".brulion/config.json" || path == ".brulion/dictionary.txt",
                    "{}",
                    path
                ),
            }
        }
    }
}

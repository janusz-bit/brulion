//! Property-based tests (`proptest`) for `brulion-app-projects` pure parsers, sanitizers,
//! command splitters, slug/worktree naming, and storage serialization.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_app_projects::testing::FakeProjectsFs;
use brulion_app_projects::{
    CodeProjects, MAX_CONFIG_BYTES, batch_command_line, clean_icon, clean_line, parse_config,
    parse_pull_request, preview_url_of, slug, slug_or_empty, split_command, split_windows_command,
    worktree_name,
};
use brulion_host::testing::{FakeSpawner, FixedClock};
use brulion_host::{Exit, Output};
use proptest::prelude::*;

proptest! {
    #[test]
    fn slug_is_valid_ascii_and_bounded(input in "\\PC{0,120}") {
        let s = slug(&input);
        prop_assert!(!s.is_empty());
        // `acp::project_slug` stops once len >= 40 after pushing a dash + alphanumeric (max 41).
        prop_assert!(s.len() <= 41);
        prop_assert!(!s.starts_with('-'));
        prop_assert!(!s.ends_with('-'));
        prop_assert!(s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'));

        let maybe = slug_or_empty(&input);
        prop_assert!(maybe.len() <= 41);
        prop_assert!(!maybe.starts_with('-'));
        prop_assert!(!maybe.ends_with('-'));
        if !maybe.is_empty() {
            prop_assert_eq!(maybe, s);
        }
    }

    #[test]
    fn clean_icon_bounded_and_no_control(input in "\\PC{0,80}") {
        let icon = clean_icon(&input);
        prop_assert!(icon.encode_utf16().count() <= 16);
        if let Some(first) = icon.chars().next() {
            prop_assert!(!first.is_control());
            prop_assert!(!first.is_whitespace());
        }
    }

    #[test]
    fn clean_line_trimmed_single_line(input in "\\PC{0,160}") {
        let out = clean_line(&input);
        prop_assert_eq!(out.as_str(), out.trim());
        prop_assert!(!out.contains('\n'));
        prop_assert!(!out.contains('\r'));
        prop_assert!(!out.contains('\x1b'));
        prop_assert!(!out.contains('\0'));
    }

    #[test]
    fn parse_config_never_panics_on_arbitrary_bytes(bytes in prop::collection::vec(any::<u8>(), 0..512)) {
        let fs = FakeProjectsFs::new();
        fs.mkdir("/tmp/proj");
        let cfg = parse_config(&bytes, "/tmp/proj", &fs);
        prop_assert!(cfg.found);
        prop_assert!(cfg.scripts.len() <= 50);
    }

    #[test]
    fn parse_config_rejects_oversized_input(extra in 1usize..=64) {
        let fs = FakeProjectsFs::new();
        fs.mkdir("/tmp/proj");
        let bytes = vec![b' '; MAX_CONFIG_BYTES + extra];
        let cfg = parse_config(&bytes, "/tmp/proj", &fs);
        prop_assert!(cfg.found);
        prop_assert!(!cfg.error.is_empty());
        prop_assert!(cfg.scripts.is_empty());
    }

    #[test]
    fn preview_url_of_only_allows_http_https_with_host(input in "\\PC{0,120}") {
        let out = preview_url_of(&input);
        if !out.is_empty() {
            let lower = out.to_ascii_lowercase();
            prop_assert!(lower.starts_with("http://") || lower.starts_with("https://"));
        }
    }

    #[test]
    fn parse_pull_request_roundtrips_numbers_and_urls(
        n in 1i32..=999_999_999,
        owner in "[a-z0-9]{1,12}",
        repo in "[a-z0-9]{1,12}",
    ) {
        prop_assert_eq!(parse_pull_request(&n.to_string()), n);
        prop_assert_eq!(parse_pull_request(&format!("  #{n}  ")), n);
        prop_assert_eq!(
            parse_pull_request(&format!("https://github.com/{owner}/{repo}/pull/{n}")),
            n
        );
        prop_assert_eq!(
            parse_pull_request(&format!("https://github.com/{owner}/{repo}/pull/{n}/files#diff-0")),
            n
        );
    }

    #[test]
    fn worktree_name_always_non_empty(
        answer in "\\PC{0,120}",
        title in "\\PC{0,80}",
        semantic in any::<bool>(),
    ) {
        let name = worktree_name(&answer, &title, "brulion/", semantic);
        prop_assert!(!name.is_empty());
        prop_assert!(!name.starts_with('-'));
        prop_assert!(!name.contains(".."));
    }

    #[test]
    fn split_command_and_windows_never_panic(line in "\\PC{0,120}") {
        let _ = split_command(&line);
        let _ = split_windows_command(&line);
    }

    #[test]
    fn batch_command_line_safe_or_rejected(
        prog in "[A-Za-z0-9_./\\\\:-]{1,32}",
        args in prop::collection::vec("[A-Za-z0-9 _./\\\\:&|^%<>()!-]{0,32}", 0..6),
    ) {
        let cmd = batch_command_line(&prog, &args);
        let has_unsafe = std::iter::once(&prog)
            .chain(args.iter())
            .any(|a| a.contains(['"', '%', '\n', '\r', '\0']));
        if has_unsafe {
            prop_assert!(cmd.is_empty());
        } else {
            prop_assert!(!cmd.contains('\r'));
            prop_assert!(!cmd.contains('\n'));
            prop_assert!(cmd.starts_with("/d /v:off /s /c \""));
            prop_assert!(cmd.ends_with('"'));
        }
    }

    #[test]
    fn projects_storage_roundtrip(
        names in prop::collection::vec("[A-Za-z0-9ąćęłńóśźżĄĆĘŁŃÓŚŹŻ _-]{1,24}", 1..5),
    ) {
        let fs = Arc::new(FakeProjectsFs::new());
        let clock = Rc::new(FixedClock::new(
            jiff::civil::date(2026, 12, 7).at(10, 0, 0, 0),
            1_796_637_600_000,
        ));
        let spawner = Rc::new(FakeSpawner::new(|_| Output {
            exit: Exit::Code(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        }));
        let stored = Rc::new(RefCell::new(Vec::<u8>::new()));
        let projects = CodeProjects::new(
            fs.clone(),
            clock.clone(),
            spawner.clone(),
            None,
        );
        {
            let s1 = Rc::clone(&stored);
            let s2 = Rc::clone(&stored);
            projects.set_storage(
                move || s1.borrow().clone(),
                move |b| *s2.borrow_mut() = b.to_vec(),
            );
        }

        let mut expected_ids = Vec::new();
        for (i, name) in names.iter().enumerate() {
            let folder = format!("/tmp/p{i}");
            fs.mkdir(&folder);
            let id = projects.add(&folder);
            if !id.is_empty() {
                projects.rename(&id, name);
                expected_ids.push(id);
            }
        }

        let reloaded = CodeProjects::new(
            fs.clone(),
            clock.clone(),
            spawner,
            None,
        );
        let s3 = Rc::clone(&stored);
        reloaded.set_storage(move || s3.borrow().clone(), |_| {});

        let got_ids: Vec<String> = reloaded.projects().into_iter().map(|p| p.id).collect();
        prop_assert_eq!(got_ids, expected_ids);
    }
}

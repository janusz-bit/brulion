//! Repository addresses, Git's object ids, which files of a folder are the notebook's, and how the
//! client explains GitHub's answers (the C++ `tst_github_address`).

#![allow(clippy::type_complexity)]

mod common;

use std::rc::Rc;

use brulion_github::*;
use brulion_host::Http;
use common::{EventLoop, Net};

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn parse() {
    // (text, owner, name, ref_path, file)
    let rows: Vec<(&str, &str, &str, Vec<&str>, bool)> = vec![
        ("janusz-bit/brulion", "janusz-bit", "brulion", vec![], false),
        (
            "https://github.com/janusz-bit/brulion",
            "janusz-bit",
            "brulion",
            vec![],
            false,
        ),
        (
            "https://github.com/janusz-bit/brulion.git",
            "janusz-bit",
            "brulion",
            vec![],
            false,
        ),
        (
            "github.com/janusz-bit/brulion/",
            "janusz-bit",
            "brulion",
            vec![],
            false,
        ),
        (
            "  https://www.github.com/janusz-bit/brulion?tab=readme-ov-file#brulion \n",
            "janusz-bit",
            "brulion",
            vec![],
            false,
        ),
        (
            "https://github.com/janusz-bit/brulion/tree/main/src/app/shell/guide/pl",
            "janusz-bit",
            "brulion",
            vec!["main", "src", "app", "shell", "guide", "pl"],
            false,
        ),
        (
            "https://github.com/janusz-bit/brulion/blob/main/docs/UI.md",
            "janusz-bit",
            "brulion",
            vec!["main", "docs", "UI.md"],
            true,
        ),
        (
            "git@github.com:janusz-bit/brulion.git",
            "janusz-bit",
            "brulion",
            vec![],
            false,
        ),
        (
            "ssh://git@github.com/janusz-bit/brulion.git",
            "janusz-bit",
            "brulion",
            vec![],
            false,
        ),
        (
            "https://raw.githubusercontent.com/janusz-bit/brulion/main/README.md",
            "janusz-bit",
            "brulion",
            vec!["main", "README.md"],
            true,
        ),
        (
            "https://github.com/jan/notatki/tree/main/Notatki%20%C5%BC%C3%B3%C5%82w",
            "jan",
            "notatki",
            vec!["main", "Notatki żółw"],
            false,
        ),
        (
            "github.com/jan/notatki/tree/main/Zażółć gęślą",
            "jan",
            "notatki",
            vec!["main", "Zażółć gęślą"],
            false,
        ),
        (
            "github.com/jan/notatki/tree/feature/x/Dziennik",
            "jan",
            "notatki",
            vec!["feature", "x", "Dziennik"],
            false,
        ),
        (
            "https://github.com/jan/notatki/issues/12",
            "jan",
            "notatki",
            vec![],
            false,
        ),
        (
            "jan_k/my.notes-2026",
            "jan_k",
            "my.notes-2026",
            vec![],
            false,
        ),
    ];
    for (text, owner, name, ref_path, file) in rows {
        let address = parse_repo_address(text).unwrap_or_else(|| panic!("{text:?} is an address"));
        assert_eq!(address.owner, owner, "{text:?}");
        assert_eq!(address.name, name, "{text:?}");
        assert_eq!(address.ref_path, strings(&ref_path), "{text:?}");
        assert_eq!(address.file, file, "{text:?}");
    }
}

#[test]
fn refused() {
    let too_long = format!("{}/x", "a".repeat(40));
    let rows = [
        "",
        "   ",
        "jan",
        "https://github.com/jan",
        "https://gitlab.com/jan/notatki",
        "git@codeberg.org:jan/notatki.git",
        "https://github.com/settings/tokens",
        "https://github.com/orgs/brulion",
        "-jan/notatki",
        "jan/..",
        "żółw/notatki",
        "ftp://github.com/jan/notatki",
        too_long.as_str(),
    ];
    for text in rows {
        assert_eq!(parse_repo_address(text), None, "{text:?}");
    }
}

#[test]
fn split_ref_path_rows() {
    // (ref_path, branches, file, branch, folder)
    let path = ["feature", "x", "Dziennik"];
    let rows: Vec<(Vec<&str>, Vec<&str>, bool, &str, &str)> = vec![
        (
            path.to_vec(),
            vec!["main", "feature", "feature/x"],
            false,
            "feature/x",
            "Dziennik",
        ),
        (path.to_vec(), vec!["main"], false, "feature", "x/Dziennik"),
        (
            vec!["feature-2", "a"],
            vec!["feature"],
            false,
            "feature-2",
            "a",
        ),
        (
            vec!["main", "docs", "UI.md"],
            vec!["main"],
            true,
            "main",
            "docs",
        ),
        (vec!["main", "README.md"], vec!["main"], true, "main", ""),
        (vec![], vec!["main"], false, "", ""),
    ];
    for (ref_path, branches, file, branch, folder) in rows {
        let (b, f) = split_ref_path(&strings(&ref_path), &strings(&branches), file);
        assert_eq!((b.as_str(), f.as_str()), (branch, folder), "{ref_path:?}");
    }
}

#[test]
fn folders() {
    // (folder, normalized: None when invalid)
    let rows: Vec<(&str, Option<&str>)> = vec![
        ("", Some("")),
        ("/Notatki//Dziennik/", Some("Notatki/Dziennik")),
        ("  Notatki  ", Some("Notatki")),
        ("Żółw", Some("Żółw")),
        ("Notatki/../x", None),
        ("./Notatki", None),
        ("Notatki\\Dziennik", None),
        ("Nota\ttki", None),
        ("/ A", Some("A")),
        ("Notatki / Dziennik ", Some("Notatki/Dziennik")),
        ("a/ /b", Some("a/b")),
        ("x/ ./y", None),
        ("/\tx", None),
    ];
    for (folder, normalized) in rows {
        assert_eq!(
            normalize_folder(folder).as_deref(),
            normalized,
            "{folder:?}"
        );
    }
}

#[test]
fn folders_are_composed() {
    // A decomposed "Żółw" (Z, combining dot above, o, combining acute, …) comes out composed.
    let decomposed = "Z\u{307}o\u{301}"; // "Żó"
    assert_eq!(normalize_folder(decomposed).as_deref(), Some("Żó"));
}

#[test]
fn branch_names() {
    let rows = [
        ("main", true),
        ("feature/notatki", true),
        ("poprawki-żółw", true),
        ("brulion/20261108-100000", true),
        ("", false),
        ("a..b", false),
        ("a b", false),
        ("x/.hidden", false),
        ("x.lock", false),
        ("x/", false),
        ("x.", false),
        ("@", false),
        ("x@{1}", false),
        ("a:b", false),
        ("-x", false),
    ];
    for (branch, valid) in rows {
        assert_eq!(is_valid_branch_name(branch), valid, "{branch:?}");
    }
}

#[test]
fn urls() {
    assert_eq!(
        web_url("janusz-bit", "brulion", "", "").to_display_string(),
        "https://github.com/janusz-bit/brulion"
    );
    assert_eq!(
        web_url("janusz-bit", "brulion", "main", "src/app/shell/guide/pl").to_display_string(),
        "https://github.com/janusz-bit/brulion/tree/main/src/app/shell/guide/pl"
    );
    assert_eq!(
        web_url("jan", "notatki", "main", "Notatki żółw").to_encoded(),
        "https://github.com/jan/notatki/tree/main/Notatki%20%C5%BC%C3%B3%C5%82w"
    );
    assert_eq!(
        commit_url("jan", "notatki", "ce013625030ba8dba906f756967f9e9ca394464a")
            .to_display_string(),
        "https://github.com/jan/notatki/commit/ce013625030ba8dba906f756967f9e9ca394464a"
    );
    assert_eq!(
        file_url("jan", "notatki", "main", "Dziennik/2026-11-08.md").to_display_string(),
        "https://github.com/jan/notatki/blob/main/Dziennik/2026-11-08.md"
    );
    let token = new_token_url(false);
    assert_eq!(token.host(), "github.com");
    assert!(token.to_encoded().contains("scopes=repo"));
    assert!(
        new_token_url(true)
            .to_encoded()
            .contains("scopes=public_repo")
    );
    // Parsed back: the same repository, branch and folder.
    let again = parse_repo_address(
        &web_url("jan", "notatki", "main", "Notatki żółw/Dziennik").to_display_string(),
    )
    .expect("an address");
    assert_eq!(
        again.ref_path,
        strings(&["main", "Notatki żółw", "Dziennik"])
    );
    assert_eq!(full_name("jan", "notatki"), "jan/notatki");
    assert_eq!(encode_path("a b/ż#?.md"), "a%20b/%C5%BC%23%3F.md");
}

#[test]
fn blob_ids() {
    // git hash-object --stdin
    assert_eq!(blob_sha(b""), "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391");
    assert_eq!(
        blob_sha(b"hello\n"),
        "ce013625030ba8dba906f756967f9e9ca394464a"
    );
    assert_eq!(
        blob_sha(b"test content\n"),
        "d670460b4b4aece5915caf5c68d12f560a9fe3e4"
    );
    assert_eq!(
        blob_sha("Zażółć gęślą jaźń\n".as_bytes()),
        "57215003682e7c7c58c1564c394431554a5c14df"
    );
    assert!(is_sha("57215003682e7c7c58c1564c394431554a5c14df"));
    assert!(is_sha("57215003682E7C7C58C1564C394431554A5C14DF"));
    assert!(!is_sha("57215003682e7c7c58c1564c394431554a5c14d"));
    assert!(!is_sha("57215003682e7c7c58c1564c394431554a5c14dg"));
    assert_eq!(
        short_sha("57215003682E7C7C58C1564C394431554A5C14DF"),
        "5721500"
    );
}

#[test]
fn lfs_pointers() {
    assert!(is_lfs_pointer(
        b"version https://git-lfs.github.com/spec/v1\n\
          oid sha256:4d7a214614ab2935c943f9e0ff69d22eadbb8f32b1258daaa5e2ca24d17e2393\n\
          size 12345\n"
    ));
    assert!(is_lfs_pointer(
        b"version https://hawser.github.com/spec/v1\noid sha256:4d7a\nsize 1\n"
    ));
    assert!(!is_lfs_pointer(
        b"# version https://git-lfs.github.com/spec/v1\n"
    ));
    let mut big = b"version https://git-lfs.github.com/spec/v1\n".to_vec();
    big.extend(std::iter::repeat_n(b'x', 2000));
    assert!(!is_lfs_pointer(&big));
    assert!(!is_lfs_pointer(
        "Notatka o LFS: version https://git-lfs.github.com/spec/v1\n".as_bytes()
    ));
}

#[test]
fn notebook_paths() {
    let rows = [
        ("Zażółć gęślą.md", true),
        ("Dziennik/2026-11-08.md", true),
        ("assets/kot.png", true),
        (".brulion/config.json", true),
        // The notebook's dictionary and comments: its own files of the settings folder …
        (".brulion/dictionary.txt", true),
        (".brulion/comments/20261129-101200-ania-k3f9.md", true),
        (".brulion/comments/zażółć-gęślą-jaźń.md", true),
        // … by exactly these names.
        (".brulion/comments", false),
        (".brulion/comments/", false),
        (".brulion/comments/.md", false),
        (".brulion/comments/.ukryty.md", false),
        (".brulion/comments/a.txt", false),
        (".brulion/comments/a.MD", false),
        (".brulion/comments/x/a.md", false),
        (".brulion/comments/../../poza.md", false),
        (".brulion/comments/../dictionary.txt", false),
        (".brulion/comments/..\\..\\poza.md", false),
        (".brulion/comments/a\\..\\..\\poza.md", false),
        (".brulion/comments/a\\b.md", false),
        (".brulion/comments\\a.md", false),
        (".brulion\\dictionary.txt", false),
        (".brulion/Comments/a.md", false),
        (".Brulion/comments/a.md", false),
        (".BRULION/dictionary.txt", false),
        (".brulion/DICTIONARY.TXT", false),
        (".brulion/dictionary.txt/x.md", false),
        (".brulion/dictionary.txt.", false),
        (".brulion/dictionary.txt ", false),
        (".brulion//dictionary.txt", false),
        ("./.brulion/dictionary.txt", false),
        ("/.brulion/dictionary.txt", false),
        ("a/../.brulion/dictionary.txt", false),
        ("Dziennik/.brulion/dictionary.txt", false),
        ("Dziennik/.brulion/comments/a.md", false),
        ("BRULIO~1/dictionary.txt", false),
        (".brulion/chats/wątek.json", false),
        (".brulion/state.json", false),
        (".gitignore", false),
        ("docs/.editorconfig", false),
        (".github/workflows/ci.yml", false),
        (".obsidian/app.json", false),
        (".brulion/other.json", false),
        (".trash/old.md", false),
        ("notes.md.part", false),
        ("node_modules/x/README.md", false),
        ("", false),
    ];
    for (path, notebook) in rows {
        assert_eq!(is_notebook_path(path), notebook, "{path:?}");
    }
}

#[test]
fn errors() {
    // (status, body, header name, header value, timed out, code)
    let rows: Vec<(i32, &str, &str, &str, bool, &str)> = vec![
        (
            401,
            r#"{"message":"Bad credentials"}"#,
            "",
            "",
            false,
            "auth",
        ),
        (
            403,
            r#"{"message":"API rate limit exceeded for 192.0.2.1."}"#,
            "x-ratelimit-remaining",
            "0",
            false,
            "rate-limited",
        ),
        (
            403,
            r#"{"message":"You have exceeded a secondary rate limit."}"#,
            "retry-after",
            "60",
            false,
            "rate-limited",
        ),
        (429, "{}", "", "", false, "rate-limited"),
        (
            403,
            r#"{"message":"Resource not accessible by personal access token"}"#,
            "x-ratelimit-remaining",
            "4990",
            false,
            "forbidden",
        ),
        (
            404,
            r#"{"message":"Not Found"}"#,
            "",
            "",
            false,
            "not-found",
        ),
        (
            409,
            r#"{"message":"Git Repository is empty."}"#,
            "",
            "",
            false,
            "empty-repository",
        ),
        (
            409,
            r#"{"message":"is at abc but expected def"}"#,
            "",
            "",
            false,
            "conflict",
        ),
        (
            422,
            r#"{"message":"Update is not a fast forward"}"#,
            "",
            "",
            false,
            "not-fast-forward",
        ),
        (
            422,
            r#"{"message":"Validation Failed","errors":[{"message":"A pull request already exists for jan:x."}]}"#,
            "",
            "",
            false,
            "validation",
        ),
        (502, "<html>Bad gateway</html>", "", "", false, "server"),
        (0, "", "", "", true, "timeout"),
        (0, "", "", "", false, "network"),
    ];
    for (status, body, header_name, header_value, timed_out, code) in rows {
        let mut response = Reply::new(status, body);
        response.timed_out = timed_out;
        if status == 0 {
            response.network_error = "Host api.github.com not found".to_owned();
        }
        if !header_name.is_empty() {
            response = response.with_header(header_name, header_value);
        }
        if header_name == "x-ratelimit-remaining" && header_value == "0" {
            response = response.with_header("x-ratelimit-reset", "1793955600");
        }
        let error = GitHubClient::error_of(&response);
        assert_eq!(error_code_name(error.code), code, "{status} {body}");
        assert_eq!(error.status, status);
        if code == "rate-limited" && header_name == "x-ratelimit-remaining" {
            assert_eq!(error.reset_at, 1_793_955_600_000);
        }
        if header_name == "retry-after" {
            assert_eq!(error.retry_after_seconds, 60);
        }
        if body.contains("already exists") {
            assert!(error.message.contains("A pull request already exists"));
        }
        assert_eq!(
            error.is_fatal(),
            ["auth", "rate-limited", "timeout", "network"].contains(&code),
            "{code}"
        );
    }
}

#[test]
fn token_is_masked() {
    let token = "ghp_AbCdEfGhIjKlMnOpQrStUvWxYz0123456789";
    {
        let lp = EventLoop::new();
        let net = Net::new(|_| None);
        let client = GitHubClient::new(net as Rc<dyn Http>, lp.post());
        client.set_token(&format!("  {token}\n"));
        assert!(client.has_token());
        assert_eq!(
            brulion_log::redact(&format!("token: {token}")),
            "token: ***"
        );
    }
    // Forgotten with the client.
    assert_eq!(
        brulion_log::redact(&format!("x {token}")),
        format!("x {token}")
    );
}

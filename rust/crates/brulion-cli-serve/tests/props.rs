//! Property tests (`proptest`) for pure parsers, encoders, validators, and state codecs in
//! `brulion-cli-serve`.

use brulion_acp::Scopes;
use brulion_cli_serve::acp::host::{
    HostState, PairedDevice, code_file_path_with, keep_last, pairing_link, split_command,
    terminal_qr_code, text_lines,
};
use brulion_cli_serve::authserver::{
    is_allowed_redirect_uri, is_metadata_client_id, is_public_address, max_age_of,
};
use brulion_cli_serve::host::MemStateFs;
use brulion_cli_serve::http::{
    ParserLimits, ParserState, RequestParser, form_encode, html_escape, parse_form,
};
use brulion_cli_serve::mcpremote::decode_mcp_header_value;
use brulion_cli_serve::oauth::{
    base64url, constant_time_equals, is_pkce_challenge, pkce_matches, token_hash,
};
use brulion_crypto::sha256;
use brulion_qt::HostAddress;
use proptest::prelude::*;

fn encode_pairs(pairs: &[(String, String)]) -> Vec<u8> {
    let mut out = String::new();
    for (k, v) in pairs {
        if !out.is_empty() {
            out.push('&');
        }
        out.push_str(&form_encode(k));
        out.push('=');
        out.push_str(&form_encode(v));
    }
    out.into_bytes()
}

proptest! {
    #[test]
    fn request_parser_never_panics_and_is_chunk_invariant(
        bytes in prop::collection::vec(any::<u8>(), 0..512),
        split in 0usize..512,
    ) {
        let mut whole = RequestParser::new(ParserLimits::default());
        let st_whole = whole.feed(&bytes);

        let cut = split.min(bytes.len());
        let mut chunked = RequestParser::new(ParserLimits::default());
        let first = chunked.feed(&bytes[..cut]);
        let st_chunked = if first == ParserState::Incomplete || first == ParserState::HeadersDone {
            chunked.feed(&bytes[cut..])
        } else {
            first
        };

        // Feeding in one piece or two never panics and yields valid error status if failed.
        if st_whole == ParserState::Failed {
            let code = whole.error_status();
            prop_assert!(code >= 400);
        }
        if st_chunked == ParserState::Failed {
            let code = chunked.error_status();
            prop_assert!(code >= 400);
        }
        if st_whole == ParserState::Done && st_chunked == ParserState::Done {
            let m1 = whole.request().method.clone();
            let m2 = chunked.request().method.clone();
            let p1 = whole.request().path.clone();
            let p2 = chunked.request().path.clone();
            let b1 = whole.request().body.clone();
            let b2 = chunked.request().body.clone();
            prop_assert_eq!(m1, m2);
            prop_assert_eq!(p1, p2);
            prop_assert_eq!(b1, b2);
        }
    }

    #[test]
    fn form_encode_parse_roundtrip(
        pairs in prop::collection::vec(
            ("[a-zA-Z0-9_ąęółśżźćń]{1,12}", "[ -~ąęółśżźćńĄĘÓŁŚŻŹĆŃ]{0,32}"),
            1..8,
        )
    ) {
        let encoded = encode_pairs(&pairs);
        let parsed = parse_form(&encoded);
        prop_assert_eq!(parsed, Some(pairs));
    }

    #[test]
    fn html_escape_removes_raw_metacharacters(text in ".*") {
        let escaped = html_escape(&text);
        prop_assert!(!escaped.contains('<'));
        prop_assert!(!escaped.contains('>'));
        prop_assert!(!escaped.contains('"'));
        prop_assert!(!escaped.contains('\''));
    }

    #[test]
    fn oauth_crypto_and_pkce_invariants(
        verifier in "[A-Za-z0-9._~-]{43,128}",
        other in prop::collection::vec(any::<u8>(), 0..64),
        a in prop::collection::vec(any::<u8>(), 0..64),
        b in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let b64 = base64url(&other);
        prop_assert!(!b64.contains('+'));
        prop_assert!(!b64.contains('/'));
        prop_assert!(!b64.contains('='));

        let eq_ct = constant_time_equals(&a, &b);
        let eq_std = a == b;
        prop_assert_eq!(eq_ct, eq_std);

        let hash = token_hash(&verifier);
        prop_assert_eq!(hash.len(), 43);
        let valid_hash = is_pkce_challenge(&hash);
        prop_assert!(valid_hash);

        let digest = sha256(verifier.as_bytes());
        let challenge = base64url(&digest);
        let valid_challenge = is_pkce_challenge(&challenge);
        prop_assert!(valid_challenge);
        let matches = pkce_matches(&verifier, &challenge);
        prop_assert!(matches);

        let mut mutated = verifier.clone();
        mutated.push('x');
        let mutated_matches = pkce_matches(&mutated, &challenge);
        prop_assert!(!mutated_matches);
    }

    #[test]
    fn private_ipv4_ranges_never_classified_as_public(
        b in any::<u8>(),
        c in any::<u8>(),
        d in any::<u8>(),
    ) {
        let samples = [
            format!("10.{b}.{c}.{d}"),
            format!("127.{b}.{c}.{d}"),
            format!("192.168.{c}.{d}"),
            format!("169.254.{c}.{d}"),
            format!("172.{}.{c}.{d}", 16 + (b % 16)),
            format!("100.{}.{c}.{d}", 64 + (b % 64)),
            format!("0.{b}.{c}.{d}"),
        ];
        for ip in &samples {
            let addr = HostAddress::parse(ip);
            let public = is_public_address(&addr);
            prop_assert!(!public);
        }
    }

    #[test]
    fn auth_validators_and_max_age_bounds(text in ".*") {
        let age = max_age_of(&text);
        prop_assert!(age >= 60);
        prop_assert!(age <= 86400);
        let _ = is_metadata_client_id(&text);
        let _ = is_allowed_redirect_uri(&text);
        let _ = decode_mcp_header_value(text.as_bytes());
    }

    #[test]
    fn acp_host_text_lines_keep_last_and_split_invariants(
        lines in prop::collection::vec("[a-zA-Z0-9 żółw]{0,20}", 0..20),
        start in -5i32..25,
        limit in -5i32..25,
        raw in prop::collection::vec(any::<u8>(), 0..128),
        cap in 1usize..128,
        cmd in ".*",
    ) {
        let joined = lines.join("\n");
        let sliced = text_lines(&joined, start, limit);
        prop_assert!(sliced.len() <= joined.len());

        let (kept_all, trunc_zero) = keep_last(&raw, 0);
        prop_assert_eq!(&kept_all, &raw);
        prop_assert!(!trunc_zero);

        let (kept, truncated) = keep_last(&raw, cap);
        prop_assert!(kept.len() <= cap);
        prop_assert_eq!(truncated, raw.len() > cap);
        prop_assert!(raw.ends_with(&kept));

        let _ = split_command(&cmd);
    }

    #[test]
    fn code_file_path_never_escapes_project_root(
        rel in "[a-zA-Z0-9._/-]{0,60}",
        write in any::<bool>(),
    ) {
        let mut fs = MemStateFs::new();
        fs.insert_dir("/proj/sub");
        fs.insert_file("/proj/sub/a.rs", b"fn a() {}".to_vec());
        fs.insert_file("/proj/.git/config", b"[core]".to_vec());
        let resolved = code_file_path_with(&fs, "/proj", &rel, write);
        if !resolved.is_empty() {
            let inside = resolved == "/proj" || resolved.starts_with("/proj/");
            prop_assert!(inside);
            if write {
                let touches_git = resolved == "/proj/.git" || resolved.starts_with("/proj/.git/");
                prop_assert!(!touches_git);
                prop_assert!(resolved != "/proj");
            }
        }
    }

    #[test]
    fn host_state_json_roundtrip_and_pairing_link(
        dev_id in "[a-z0-9_]{3,16}",
        dev_name in "[A-Za-z0-9 żółw]{1,24}",
        url_host in "[a-z0-9]{1,12}",
        code in "[A-Z2-9]{8}",
    ) {
        let state = HostState {
            devices: vec![PairedDevice {
                id: dev_id,
                name: dev_name,
                token_hash: "0123456789abcdef".repeat(4),
                created_ms: Some(1_794_744_000_000),
                last_used_ms: Some(1_794_744_060_000),
                scopes: Scopes::ALL,
            }],
            pairing_hash: "fedcba9876543210".repeat(4),
            pairing_expires_ms: Some(1_794_744_600_000),
            pairing_attempts: 2,
            public_url: format!("https://{url_host}.example:8790"),
        };
        let encoded = state.to_json();
        let decoded = HostState::from_json(&encoded);
        prop_assert_eq!(decoded.devices.len(), 1);
        prop_assert_eq!(&decoded.devices[0].id, &state.devices[0].id);
        prop_assert_eq!(&decoded.devices[0].name, &state.devices[0].name);
        prop_assert_eq!(&decoded.public_url, &state.public_url);
        prop_assert_eq!(decoded.pairing_attempts, 2);

        let link = pairing_link(&format!("https://{url_host}.example:8790"), &code);
        prop_assert!(link.starts_with("brulion://pair?"));
        let qr = terminal_qr_code(&link);
        prop_assert!(!qr.is_empty());
    }
}

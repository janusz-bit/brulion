use std::collections::HashMap;
use std::fs;

use brulion_tailscale::{
    HostAddress, Identity as TailscaleIdentity, PeerFacts, decide, is_tailnet_host, parse_status,
    plan_trust,
};
use jiff::tz::TimeZone;

use crate::acp_agents::tailscale::inspect_offer_input;
use crate::acp_agents::usage_limits::{inspect_limits_local_for_home, scan_usage_for_home};

#[test]
fn tailscale_status_and_trust_plan_parsing() {
    let mock_status_json = br#"{
            "BackendState": "Running",
            "Self": {
                "DNSName": "laptop.tail1ea20e.ts.net.",
                "HostName": "laptop",
                "TailscaleIPs": ["100.98.93.10", "fd7a:115c:a1e0::10"],
                "UserID": 42
            },
            "CurrentTailnet": {
                "Name": "jan.github"
            },
            "User": {
                "42": {
                    "LoginName": "jan@github",
                    "DisplayName": "Jan Kowalski"
                }
            },
            "Peer": {
                "node-workstation": {
                    "DNSName": "nixos.tail1ea20e.ts.net.",
                    "HostName": "nixos",
                    "OS": "linux",
                    "Online": true,
                    "UserID": 42
                },
                "node-colleague": {
                    "DNSName": "friend.tail1ea20e.ts.net.",
                    "HostName": "friend",
                    "OS": "macos",
                    "Online": false,
                    "UserID": 99
                }
            }
        }"#;

    let status = parse_status(mock_status_json).expect("valid Tailscale status JSON");
    assert!(status.running());
    assert_eq!(status.dns_name, "laptop.tail1ea20e.ts.net");
    assert_eq!(status.login, "jan@github");
    assert_eq!(status.tailnet, "jan.github");
    assert_eq!(status.peers.len(), 2);

    // Tailnet host detection (MagicDNS, IPv4 CGNAT, IPv6 tailnet, vs public/LAN).
    assert!(is_tailnet_host("nixos.tail1ea20e.ts.net"));
    assert!(is_tailnet_host("100.98.93.11"));
    assert!(is_tailnet_host("[fd7a:115c:a1e0::11]"));
    assert!(!is_tailnet_host("example.com"));
    assert!(!is_tailnet_host("192.168.1.50"));

    // Trust plan & decision for tailnet peer of same user.
    let tailnet_facts = PeerFacts {
        peer: HostAddress::parse("100.98.93.11"),
        listens_on_loopback_only: false,
        behind_serve: false,
        has_serve_header: false,
        serve_login: String::new(),
    };
    let plan = plan_trust(&tailnet_facts);
    assert!(plan.ask_whois);
    assert!(!plan.serve_header);
    assert!(!plan.header_ignored);

    let peer_identity = TailscaleIdentity {
        login: "jan@github".to_owned(),
        display_name: "Jan Kowalski".to_owned(),
        node: "nixos".to_owned(),
        node_dns_name: "nixos.tail1ea20e.ts.net".to_owned(),
        tags: Vec::new(),
        user_id: 42,
    };
    let allowed = ["jan@github"];
    let ok_judgement = decide(
        &tailnet_facts,
        Some(&peer_identity),
        &allowed,
        &status.dns_name,
    );
    assert!(ok_judgement.trusted, "{ok_judgement:?}");

    // Self node must be refused even when login matches.
    let self_identity = TailscaleIdentity {
        node_dns_name: "laptop.tail1ea20e.ts.net".to_owned(),
        ..peer_identity
    };
    let self_judgement = decide(
        &tailnet_facts,
        Some(&self_identity),
        &allowed,
        &status.dns_name,
    );
    assert!(!self_judgement.trusted);

    // Inspect a brulion:// host offer pointing at the user's own tailnet peer.
    let offer = inspect_offer_input(
        "brulion://pair?url=https%3A%2F%2Fnixos.tail1ea20e.ts.net%3A8790&host=nixos&code=ABCD-EFGH&agents=claude,codex",
        None,
        Some(&status),
    );
    assert!(offer.dto.valid);
    assert_eq!(offer.dto.url, "https://nixos.tail1ea20e.ts.net:8790");
    assert!(offer.dto.is_tailnet_host);
    assert!(offer.dto.ask_whois);
    assert!(offer.dto.trusted);
    assert!(offer.dto.has_pairing_code);
    assert_eq!(offer.pairing_code, "ABCDEFGH");
    assert_eq!(offer.dto.agents, vec!["claude", "codex"]);

    // Inspect a JSON HostOffer via brulion_acp::hostoffer::host_offers.
    let json_offer = inspect_offer_input(
        r#"{"url":"http://nixos.tail1ea20e.ts.net:8790","host":"nixos","agents":[{"id":"claude","name":"Claude Code"}]}"#,
        None,
        Some(&status),
    );
    assert!(json_offer.dto.valid);
    assert!(json_offer.dto.trusted);
    assert_eq!(json_offer.dto.agents, vec!["claude"]);
}

#[test]
fn agent_usage_and_limits_graceful_on_empty_dirs() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().to_string_lossy().into_owned();
    let env_map: HashMap<String, String> = HashMap::new();
    let now_ms = brulion_agentlimits::iso_text_ms("2026-12-08T12:00:00Z").unwrap();

    // Empty home directory produces graceful zeros and unsigned-in accounts.
    let empty_usage = scan_usage_for_home(&home, &env_map, "", 30, now_ms, TimeZone::UTC);
    assert_eq!(empty_usage.total_tokens, 0);
    assert_eq!(empty_usage.requests, 0);
    assert_eq!(empty_usage.estimated_cost_usd, 0.0);
    assert!(empty_usage.models.is_empty());
    assert_eq!(empty_usage.providers.len(), 2);

    let empty_limits = inspect_limits_local_for_home(&home, &env_map, now_ms);
    assert_eq!(empty_limits.accounts.len(), 2);
    for acc in &empty_limits.accounts {
        assert!(!acc.signed_in);
        assert!(acc.windows.is_empty());
        assert_eq!(acc.status, "no_credentials");
    }

    // Write a real Claude Code JSONL usage entry and verify tokens + API-equivalent USD cost.
    let claude_proj = dir.path().join(".claude").join("projects").join("demo");
    fs::create_dir_all(&claude_proj).unwrap();
    let log_line = concat!(
        r#"{"type":"assistant","timestamp":"2026-12-08T10:15:00Z","cwd":"/work/demo","#,
        r#""requestId":"req_1","message":{"id":"msg_1","model":"claude-sonnet-4-5","#,
        r#""usage":{"input_tokens":10000,"output_tokens":2000,"cache_read_input_tokens":5000}}}"#,
        "\n"
    );
    fs::write(claude_proj.join("session.jsonl"), log_line).unwrap();

    let populated_usage = scan_usage_for_home(&home, &env_map, "", 30, now_ms, TimeZone::UTC);
    assert_eq!(populated_usage.input_tokens, 10_000);
    assert_eq!(populated_usage.output_tokens, 2_000);
    assert_eq!(populated_usage.cache_read_tokens, 5_000);
    assert_eq!(populated_usage.total_tokens, 17_000);
    assert_eq!(populated_usage.requests, 1);
    assert!(populated_usage.estimated_cost_usd > 0.0);
    assert_eq!(populated_usage.models.len(), 1);
    assert_eq!(populated_usage.models[0].model, "claude-sonnet-4-5");
}

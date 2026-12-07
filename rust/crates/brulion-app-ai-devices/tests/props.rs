use std::collections::BTreeMap;

use brulion_acp::{DeviceKind, RemoteChat, Scope, Scopes};
use brulion_agentusage::{Tokens, Totals};
use brulion_app_ai_devices::agentlimits::reset_text;
use brulion_app_ai_devices::agentshare::{Launch, lan_address, serve_arguments};
use brulion_app_ai_devices::agentusage::{cost_text, tokens_text, tokens_words};
use brulion_app_ai_devices::aiask::cleaned;
use brulion_app_ai_devices::aireportdraft::{AiReportDraft, BuildInfo};
use brulion_app_ai_devices::deviceaccess::{allow_for, allow_from_json, allow_json, with_scope};
use brulion_app_ai_devices::devicethreads::{
    ActiveThreads, DeviceSnapshot, DeviceThreads, RowKind, device_rows,
};
use brulion_app_ai_devices::localai::{image_tokens_for, safe_name};
use brulion_app_ai_devices::types::{format_data_size, set_scope_flag, split_command};
use brulion_qt::HostAddress;
use jiff::tz::TimeZone;
use proptest::prelude::*;

fn arb_scopes() -> impl Strategy<Value = Scopes> {
    (any::<bool>(), any::<bool>(), any::<bool>()).prop_map(|(see, steer, start)| {
        let mut s = Scopes::NONE;
        if see {
            s.insert(Scopes::of(Scope::See));
        }
        if steer {
            s.insert(Scopes::of(Scope::Steer));
        }
        if start {
            s.insert(Scopes::of(Scope::Start));
        }
        s
    })
}

fn arb_scope() -> impl Strategy<Value = Scope> {
    prop_oneof![Just(Scope::See), Just(Scope::Steer), Just(Scope::Start)]
}

proptest! {
    #[test]
    fn allow_json_round_trips_any_non_empty_keys(
        entries in prop::collection::btree_map("[a-zA-Z0-9_#.:/*-]{1,24}", arb_scopes(), 0..16)
    ) {
        let json = allow_json(&entries);
        let back = allow_from_json(&json);
        prop_assert_eq!(back, entries);
    }

    #[test]
    fn with_scope_toggles_only_target_bit(
        entries in prop::collection::btree_map("[a-z0-9_#*]{1,12}", arb_scopes(), 0..8),
        key in "[a-z0-9_#]{1,12}",
        scope in arb_scope(),
        on in any::<bool>()
    ) {
        let updated = with_scope(entries.clone(), &key, scope, on);
        let got = updated[&key];
        prop_assert_eq!(got.contains(scope), on);
        let base = entries.get(&key).copied()
            .unwrap_or_else(|| entries.get("*").copied().unwrap_or(Scopes::ALL));
        for other in [Scope::See, Scope::Steer, Scope::Start] {
            if other != scope {
                prop_assert_eq!(got.contains(other), base.contains(other));
            }
        }
    }

    #[test]
    fn allow_for_always_includes_wildcard_and_strips_prefix(
        url in "http://[a-z]{2,8}:8790",
        devs in prop::collection::vec(("[a-z0-9_]{1,8}", arb_scopes()), 0..8),
        default_scopes in arb_scopes(),
    ) {
        let mut map = BTreeMap::new();
        map.insert("*".to_owned(), default_scopes);
        for (d, s) in &devs {
            let full = format!("{url}#{d}");
            map.insert(full, *s);
        }
        map.insert("http://other.example:8790#dev_x".to_owned(), Scopes::NONE);
        let per = allow_for(&map, &url);
        prop_assert_eq!(per.get("*").copied(), Some(default_scopes));
        prop_assert!(!per.contains_key("dev_x"));
        for (d, _) in &devs {
            prop_assert!(per.contains_key(d));
        }
    }

    #[test]
    fn device_rows_covers_every_device_and_chat_once_and_places_this_device_first(
        specs in prop::collection::vec(
            (
                "[a-z]{1,6}",
                prop_oneof![Just("online"), Just("asleep"), Just("offline"), Just("notPaired")],
                prop::option::of(0i64..10_000_000i64),
                prop::collection::vec(
                    prop_oneof![Just("running"), Just("queued"), Just("asking"), Just("idle"), Just("failed")],
                    0..5
                ),
            ),
            1..8
        ),
        this_idx in 0usize..8
    ) {
        let idx = this_idx % specs.len();
        let devices: Vec<DeviceSnapshot> = specs
            .into_iter()
            .enumerate()
            .map(|(i, (name, conn, last_active, states))| DeviceSnapshot {
                id: format!("dev-{i}"),
                name,
                kind: DeviceKind::Computer,
                this_device: i == idx,
                connection: conn.to_owned(),
                last_seen: last_active,
                last_active,
                scopes: Scopes::ALL,
                chats: states
                    .into_iter()
                    .enumerate()
                    .map(|(j, st)| RemoteChat {
                        path: format!("AI/{i}-{j}.md"),
                        name: format!("Chat {j}"),
                        state: st.to_owned(),
                        ..RemoteChat::default()
                    })
                    .collect(),
                agents: Vec::new(),
            })
            .collect();

        let rows = device_rows(&devices);
        let expected_rows: usize = devices.iter().map(|d| 1 + d.chats.len()).sum();
        prop_assert_eq!(rows.len(), expected_rows);
        // First row is always the header of `this_device`.
        prop_assert!(devices[rows[0].device].this_device);
        prop_assert!(rows[0].chat.is_none());

        // ActiveThreads count equals total running + waiting across all devices.
        let mut model = DeviceThreads::new();
        model.set_devices(devices);
        let active = ActiveThreads::rows(&model);
        let active_count = (model.running_count() + model.waiting_count()) as usize;
        prop_assert_eq!(active.len(), active_count);
        for row in active {
            prop_assert_eq!(row.row_kind, RowKind::Thread);
        }
    }

    #[test]
    fn cleaned_is_idempotent_and_trimmed(text in "\\PC{0,120}") {
        let once = cleaned(&text);
        let twice = cleaned(&once);
        prop_assert_eq!(once.trim(), once.as_str());
        prop_assert_eq!(twice, once);
    }

    #[test]
    fn safe_name_is_bounded_ascii_gguf(raw in "\\PC{0,200}") {
        let out = safe_name(&raw);
        prop_assert!(out.len() <= 120);
        prop_assert!(out.is_ascii());
        prop_assert!(out.to_ascii_lowercase().ends_with(".gguf"));
    }

    #[test]
    fn image_tokens_always_in_bounds(ctx in -10_000i32..200_000i32) {
        let t = image_tokens_for(ctx);
        prop_assert!((256..=1024).contains(&t));
    }

    #[test]
    fn tokens_and_cost_text_never_empty(
        n in -1_000i64..5_000_000_000i64,
        usd in 0.0f64..100_000.0f64,
        unpriced in 0i64..10i64,
    ) {
        prop_assert!(!tokens_text(n).is_empty());
        prop_assert!(!tokens_words(n).is_empty());
        let totals = Totals {
            tokens: Tokens::default(),
            cost: usd,
            unpriced_requests: unpriced,
            unpriced_tokens: 0,
        };
        prop_assert!(!cost_text(&totals).is_empty());
    }

    #[test]
    fn serve_arguments_tailscale_and_lan_always_include_vault_and_agents(
        root in "/[a-z]{1,8}/[a-z]{1,8}",
        agents_file in "/[a-z]{1,8}/agents.json",
        port in 1024u16..65535u16,
        trust in any::<bool>(),
    ) {
        let l = Launch {
            root: root.clone(),
            agents_file: agents_file.clone(),
            tailscale: true,
            trust,
            port,
            ..Launch::default()
        };
        let args = serve_arguments(&l).expect("valid tailscale launch");
        prop_assert!(args.contains(&root));
        prop_assert!(args.contains(&agents_file));
        prop_assert_eq!(args.contains(&"--no-tailnet-trust".to_owned()), !trust);
    }

    #[test]
    fn lan_address_never_picks_loopback_link_local_or_tailnet(
        octets in prop::collection::vec((0u8..=255u8, 0u8..=255u8, 0u8..=255u8, 1u8..=254u8), 0..10)
    ) {
        let addrs: Vec<HostAddress> = octets
            .into_iter()
            .map(|(a, b, c, d)| {
                let s = format!("{a}.{b}.{c}.{d}");
                HostAddress::parse(&s)
            })
            .collect();
        let chosen = lan_address(&addrs);
        if !chosen.is_empty() {
            let ip = HostAddress::parse(&chosen);
            prop_assert!(!ip.is_loopback());
            prop_assert!(!ip.is_in_subnet(&HostAddress::parse("169.254.0.0"), 16));
            prop_assert!(!brulion_tailscale::is_tailnet_address(&ip));
        }
    }

    #[test]
    fn report_draft_url_always_valid_and_bounded(
        reason in prop_oneof![Just("offensive"), Just("sexual"), Just("violent"), Just("harassment"), Just("misleading"), Just("other"), Just("unknown")],
        response in "\\PC{0,300}",
        question in "\\PC{0,150}",
        include_q in any::<bool>(),
    ) {
        let mut draft = AiReportDraft::new(BuildInfo::default());
        draft.set_reason(reason);
        draft.set_response(&response);
        draft.set_question(&question);
        draft.set_include_question(include_q);
        prop_assert!(draft.url().is_valid());
        prop_assert!(draft.url().to_encoded().len() <= brulion_aireport::MAX_LINK_LENGTH);
    }

    #[test]
    fn split_command_and_helpers_never_panic(
        cmd in "\\PC{0,100}",
        bytes in -10_000_000_000i64..10_000_000_000i64,
        ts in 0i64..2_000_000_000_000i64,
        s in arb_scopes(),
        flag in arb_scope(),
        on in any::<bool>(),
    ) {
        let _ = split_command(&cmd);
        prop_assert!(!format_data_size(bytes, 1).is_empty());
        prop_assert!(!reset_text(Some(ts), ts, &TimeZone::UTC).is_empty());
        let toggled = set_scope_flag(s, flag, on);
        prop_assert_eq!(toggled.contains(flag), on);
    }
}

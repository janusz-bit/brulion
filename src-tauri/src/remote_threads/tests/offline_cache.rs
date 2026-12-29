use super::*;

#[test]
fn remote_threads_offline_cache_persists_hydrates_bounds_diacritics_and_purges_on_unpair() {
    let dir = tempfile::tempdir().unwrap();
    let cache_path = dir.path().join("remote-threads-cache.json");

    let make_chat = |path: &str, name: &str| RemoteThreadSummaryDto {
        path: path.to_owned(),
        name: name.to_owned(),
        partner: "acp:claude".to_owned(),
        partner_name: "Claude Code".to_owned(),
        state: "idle".to_owned(),
        status: String::new(),
        question: String::new(),
        failure: String::new(),
        project: "brulion".to_owned(),
        worktree: "/home/user/brulion".to_owned(),
        branch: "main".to_owned(),
        messages: 2,
        waiting: 0,
        held: false,
        ended: "2026-12-20T12:00:00Z".to_owned(),
        changed: 1,
    };

    // 1. Online overview persists both host and published phone, setting `cached = false`.
    let mut online_states = vec![
        RemoteHostStateDto {
            device_id: "dev_desk".to_owned(),
            name: "NixOS".to_owned(),
            host: "100.64.0.2".to_owned(),
            url: "http://100.64.0.2:9000".to_owned(),
            online: true,
            app_available: true,
            features: vec!["app".to_owned(), "devices".to_owned()],
            revision: 7,
            chats: vec![make_chat("AI/thread--zolw.md", "Zażółć gęślą jaźń")],
            detail: None,
            agents: vec![RemoteChatPartnerDto {
                id: "acp:claude".to_owned(),
                name: "Claude Code".to_owned(),
                running: 0,
            }],
            projects: vec![RemoteProjectDto {
                id: "brulion".to_owned(),
                name: "Brulion".to_owned(),
                path: "/home/user/brulion".to_owned(),
            }],
            error: None,
            via_device_id: None,
            via_name: None,
            kind: Some("computer".to_owned()),
            connection: None,
            last_seen: None,
            can_steer: None,
            can_start: None,
            cached: false,
            last_synced_at: None,
        },
        RemoteHostStateDto {
            device_id: "dev_desk~dev_phone".to_owned(),
            name: "Pixel".to_owned(),
            host: "100.64.0.2".to_owned(),
            url: String::new(),
            online: true,
            app_available: true,
            features: Vec::new(),
            revision: 3,
            chats: vec![make_chat("AI/thread--zakupy.md", "Zakupy żółwia")],
            detail: None,
            agents: Vec::new(),
            projects: Vec::new(),
            error: None,
            via_device_id: Some("dev_desk".to_owned()),
            via_name: Some("NixOS".to_owned()),
            kind: Some("phone".to_owned()),
            connection: Some("online".to_owned()),
            last_seen: None,
            can_steer: Some(true),
            can_start: Some(false),
            cached: false,
            last_synced_at: None,
        },
    ];
    cache_apply_overview(
        Some(&cache_path),
        &mut online_states,
        &["dev_desk".to_owned()],
    );
    assert!(!online_states[0].cached);
    assert!(online_states[0].last_synced_at.is_some());
    assert!(cache_path.is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = fs::metadata(&cache_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "cache file must have 0600 permissions");
    }

    // 2. Offline host hydrates chats/projects/agents AND restores cached published phone!
    let mut offline_states = vec![RemoteHostStateDto {
        device_id: "dev_desk".to_owned(),
        name: "NixOS".to_owned(),
        host: "100.64.0.2".to_owned(),
        url: "http://100.64.0.2:9000".to_owned(),
        online: false,
        app_available: false,
        features: Vec::new(),
        revision: 0,
        chats: Vec::new(),
        detail: None,
        agents: Vec::new(),
        projects: Vec::new(),
        error: Some("connection refused".to_owned()),
        via_device_id: None,
        via_name: None,
        kind: None,
        connection: None,
        last_seen: None,
        can_steer: None,
        can_start: None,
        cached: false,
        last_synced_at: None,
    }];
    cache_apply_overview(
        Some(&cache_path),
        &mut offline_states,
        &["dev_desk".to_owned()],
    );
    assert_eq!(offline_states.len(), 2, "desktop + cached published phone");
    assert!(!offline_states[0].online);
    assert!(offline_states[0].cached);
    assert!(offline_states[0].last_synced_at.is_some());
    assert_eq!(offline_states[0].chats.len(), 1);
    assert_eq!(offline_states[0].chats[0].name, "Zażółć gęślą jaźń");
    assert_eq!(offline_states[0].projects.len(), 1);
    assert_eq!(offline_states[0].agents.len(), 1);
    assert_eq!(offline_states[1].device_id, "dev_desk~dev_phone");
    assert!(offline_states[1].cached && !offline_states[1].online);
    assert_eq!(offline_states[1].chats[0].name, "Zakupy żółwia");

    // 3. Host reachable but `appAvailable: false` hydrates cached chats with `online: false, cached: true`.
    let mut app_closed = vec![RemoteHostStateDto {
        online: true,
        app_available: false,
        chats: Vec::new(),
        projects: Vec::new(),
        agents: Vec::new(),
        cached: false,
        last_synced_at: None,
        ..offline_states[0].clone()
    }];
    cache_apply_overview(Some(&cache_path), &mut app_closed, &["dev_desk".to_owned()]);
    assert!(!app_closed[0].online);
    assert!(app_closed[0].cached);
    assert_eq!(app_closed[0].chats.len(), 1);

    // 4. Transcript persistence + offline load + remote rename/delete cache updates.
    let mut snap = RemoteThreadSnapshotDto {
        device_id: "dev_desk".to_owned(),
        path: "AI/thread--zolw.md".to_owned(),
        revision: 7,
        chat: Some(make_chat("AI/thread--zolw.md", "Zażółć gęślą jaźń")),
        detail: None,
        messages: vec![
            remote_thread_message(
                "m1".to_owned(),
                "user",
                "Sprawdź ąćęłńóśźż",
                "12:00".to_owned(),
            ),
            remote_thread_message("m2".to_owned(), "assistant", "Gotowe!", "12:01".to_owned()),
        ],
        page_loaded: true,
        error: None,
        cached: false,
        last_synced_at: None,
    };
    cache_record_transcript(Some(&cache_path), &mut snap);
    assert!(!snap.cached && snap.last_synced_at.is_some());

    let loaded = cache_load_transcript(Some(&cache_path), "dev_desk", "AI/thread--zolw.md")
        .expect("cached transcript present");
    assert!(loaded.cached && loaded.page_loaded);
    assert_eq!(loaded.messages.len(), 2);
    assert_eq!(loaded.messages[0].text, "Sprawdź ąćęłńóśźż");

    let host = FakeHost::start(|req| match req.target.as_str() {
        "chats/rename" => (
            200,
            json!({ "path": req.body["path"], "title": req.body["title"] }),
        ),
        "chats/delete" => (200, json!({ "path": req.body["path"], "deleted": true })),
        _ => (200, json!({})),
    });
    let target = RemoteTarget {
        host: host.device("dev_desk", "NixOS"),
        relay: None,
    };
    let ren = tauri::async_runtime::block_on(rename_remote_thread(
        &target,
        "AI/thread--zolw.md",
        "Przemianowany żółw",
        Some(&cache_path),
    ))
    .expect("rename_remote_thread");
    assert_eq!(ren.message.as_deref(), Some("Przemianowany żółw"));
    let after_ren =
        cache_load_transcript(Some(&cache_path), "dev_desk", "AI/thread--zolw.md").unwrap();
    assert_eq!(
        after_ren.chat.as_ref().map(|c| c.name.as_str()),
        Some("Przemianowany żółw")
    );

    let del = tauri::async_runtime::block_on(delete_remote_thread(
        &target,
        "AI/thread--zolw.md",
        Some(&cache_path),
    ))
    .expect("delete_remote_thread");
    assert_eq!(del.flag, Some(true));
    assert!(cache_load_transcript(Some(&cache_path), "dev_desk", "AI/thread--zolw.md").is_none());

    // 5. Strict size and count bounds: 60 hosts -> <= 50, 60 chats -> <= 50, 400 KiB transcript -> <= 256 KiB.
    {
        let _guard = REMOTE_CACHE_LOCK.lock().unwrap();
        let mut big_cache = load_remote_cache_locked(&cache_path);
        for i in 0..60 {
            let id = format!("dev_extra_{i:02}");
            let mut chats = Vec::new();
            let mut transcripts = BTreeMap::new();
            for c in 0..60 {
                let p = format!("AI/thread--c{c:02}.md");
                chats.push(make_chat(&p, &format!("Wątek {c}")));
                let mut msgs = Vec::new();
                if i == 59 && c == 59 {
                    for m in 0..20 {
                        msgs.push(remote_thread_message(
                            format!("m{m}"),
                            "assistant",
                            &"żółw_12345".repeat(2_000),
                            "12:00".to_owned(),
                        ));
                    }
                }
                transcripts.insert(
                    p.to_ascii_lowercase(),
                    CachedRemoteTranscript {
                        path: p,
                        revision: 1,
                        chat: None,
                        detail: None,
                        messages: msgs,
                        last_synced_at: iso_ms(1_700_000_000_000 + c as i64),
                        last_synced_ms: 1_700_000_000_000 + c as i64,
                    },
                );
            }
            big_cache.hosts.insert(
                id.clone(),
                CachedRemoteHostEntry {
                    device_id: id,
                    name: format!("Host {i}"),
                    host: "100.64.0.9".to_owned(),
                    url: "http://100.64.0.9:9000".to_owned(),
                    features: Vec::new(),
                    revision: 1,
                    chats,
                    agents: Vec::new(),
                    projects: Vec::new(),
                    via_device_id: None,
                    via_name: None,
                    kind: None,
                    last_seen: None,
                    can_steer: None,
                    can_start: None,
                    last_synced_at: iso_ms(1_700_000_100_000 + i as i64),
                    last_synced_ms: 1_700_000_100_000 + i as i64,
                    transcripts,
                },
            );
        }
        save_remote_cache_locked(&cache_path, &mut big_cache).unwrap();
        let reloaded = load_remote_cache_locked(&cache_path);
        assert!(reloaded.hosts.len() <= REMOTE_CACHE_MAX_HOSTS);
        let h59 = reloaded.hosts.get("dev_extra_59").unwrap();
        assert!(h59.chats.len() <= REMOTE_CACHE_MAX_CHATS_PER_HOST);
        assert!(h59.transcripts.len() <= REMOTE_CACHE_MAX_CHATS_PER_HOST);
        let t59 = h59.transcripts.get("ai/thread--c59.md").unwrap();
        let tr_bytes = serde_json::to_vec(t59).unwrap().len();
        assert!(
            tr_bytes <= REMOTE_CACHE_MAX_TRANSCRIPT_BYTES,
            "transcript must stay <= 256 KiB (got {tr_bytes})"
        );
    }

    // 6. Unpair purge removes the device AND its relayed published devices while keeping others.
    let mut re_seed = vec![
        RemoteHostStateDto {
            device_id: "dev_keep".to_owned(),
            name: "Keep".to_owned(),
            host: "100.64.0.3".to_owned(),
            url: "http://100.64.0.3:9000".to_owned(),
            online: true,
            app_available: true,
            features: Vec::new(),
            revision: 1,
            chats: vec![make_chat("AI/thread--keep.md", "Keep")],
            detail: None,
            agents: Vec::new(),
            projects: Vec::new(),
            error: None,
            via_device_id: None,
            via_name: None,
            kind: None,
            connection: None,
            last_seen: None,
            can_steer: None,
            can_start: None,
            cached: false,
            last_synced_at: None,
        },
        online_states[0].clone(),
        online_states[1].clone(),
    ];
    cache_apply_overview(
        Some(&cache_path),
        &mut re_seed,
        &["dev_keep".to_owned(), "dev_desk".to_owned()],
    );
    purge_remote_threads_cache_for_device(Some(&cache_path), "dev_desk");
    let after_purge = {
        let _guard = REMOTE_CACHE_LOCK.lock().unwrap();
        load_remote_cache_locked(&cache_path)
    };
    assert!(!after_purge.hosts.contains_key("dev_desk"));
    assert!(!after_purge.hosts.contains_key("dev_desk~dev_phone"));
    assert!(after_purge.hosts.contains_key("dev_keep"));
}

use super::*;

fn test_timings() -> PublisherTimings {
    PublisherTimings {
        min_interval: Duration::from_millis(20),
        republish: Duration::from_secs(60),
        retry: Duration::from_millis(50),
        retry_old: Duration::from_secs(60),
        inbox_wait_secs: 1,
        tick: Duration::from_millis(10),
        hosts_refresh: Duration::from_millis(50),
    }
}

/// The publisher of `app`, running until the value returned is dropped.
struct RunningPublisher {
    shared: Arc<PublisherShared>,
}

impl RunningPublisher {
    fn start(app: &Arc<FakePhoneApp>, timings: PublisherTimings) -> Self {
        let shared = Arc::new(PublisherShared::default());
        let (publisher_app, publisher_shared): (Arc<dyn PublisherApp>, _) =
            (app.clone(), shared.clone());
        std::thread::spawn(move || {
            run_device_publisher(publisher_app, publisher_shared, DeviceKind::Phone, timings);
        });
        Self { shared }
    }

    fn state_of(&self, host_id: &str) -> Option<PublishState> {
        self.shared
            .links()
            .iter()
            .find(|l| l.host.id == host_id)
            .map(|l| l.state())
    }
}

impl Drop for RunningPublisher {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
    }
}

#[test]
fn a_phone_publishes_its_threads_and_the_details_of_those_followed() {
    // The host says another device follows the conversation from its second answer on.
    let host = FakeHost::start(|request| match request.target.as_str() {
        "devices/publish" => (200, json!({ "watch": [THREAD_PATH] })),
        t if t.starts_with("devices/inbox") => {
            std::thread::sleep(Duration::from_millis(300));
            (200, json!({ "requests": [], "watch": [THREAD_PATH] }))
        }
        _ => (404, api_error_body("not_found", "Not found")),
    });
    let app = Arc::new(FakePhoneApp::default());
    app.revision.store(7, Ordering::SeqCst);
    *app.hosts.lock().unwrap() = vec![host.device("dev_nixos", "nixos")];
    let publisher = RunningPublisher::start(&app, test_timings());

    let first = wait_for("the first publication", || {
        host.asked("POST", "devices/publish").into_iter().next()
    });
    assert_eq!(first.auth, "Bearer bat_phone_token");
    assert_eq!(first.body["revision"], 7);
    assert_eq!(first.body["kind"], "phone");
    assert_eq!(first.body["active"], true);
    assert_eq!(first.body["chats"][0]["path"], THREAD_PATH);
    assert_eq!(first.body["chats"][0]["name"], "Zakupy na święta — żółć");
    assert_eq!(first.body["chats"][0]["state"], "running");
    assert_eq!(first.body["agents"][0]["name"], "Assistant");
    assert_eq!(
        first.body["allow"]["*"],
        json!(["see", "steer", "start"]),
        "every device paired with the host, within what the host lets it do"
    );
    assert!(
        first.body.get("details").is_none(),
        "nobody follows a conversation yet: {}",
        first.body
    );
    assert!(
        first.body.get("detail").is_none(),
        "a publication carries `details`, not chatLive's `detail`"
    );

    // The host's answer named the conversation someone follows: its details go out at once.
    let second = wait_for("the publication with details", || {
        host.asked("POST", "devices/publish").into_iter().nth(1)
    });
    assert_eq!(second.body["details"][0]["path"], THREAD_PATH);
    assert_eq!(second.body["details"][0]["partial"], "Mąka, jajka, masło…");
    assert_eq!(
        publisher.state_of("dev_nixos"),
        Some(PublishState::Publishing)
    );

    // Nothing changed: nothing more is published (the next one is a minute away) …
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(host.asked("POST", "devices/publish").len(), 2);
    // … until the conversations change.
    app.revision.store(8, Ordering::SeqCst);
    let third = wait_for("the publication after a change", || {
        host.asked("POST", "devices/publish").into_iter().nth(2)
    });
    assert_eq!(third.body["revision"], 8);

    // The inbox is a long poll with the device's token.
    let poll = wait_for("an inbox poll", || {
        host.asked("GET", "devices/inbox").into_iter().next()
    });
    assert_eq!(poll.target, "devices/inbox?wait=1");
    assert_eq!(poll.auth, "Bearer bat_phone_token");
}

#[test]
fn a_phone_runs_what_its_inbox_brings_and_reports_each_request() {
    let polls = Arc::new(AtomicU64::new(0));
    let host_polls = polls.clone();
    let host = FakeHost::start(move |request| match request.target.as_str() {
        "devices/publish" => (200, json!({ "watch": [] })),
        "devices/done" => (200, json!({})),
        t if t.starts_with("devices/inbox") => {
            // A long poll: the first one is answered when a computer asks something.
            std::thread::sleep(Duration::from_millis(250));
            if host_polls.fetch_add(1, Ordering::SeqCst) > 0 {
                return (200, json!({ "requests": [], "watch": [] }));
            }
            (
                200,
                json!({
                    "watch": [],
                    "requests": [
                        {
                            "id": "req_1",
                            "endpoint": "chats/send",
                            "body": { "path": THREAD_PATH, "text": "Dopisz mąkę i jajka", "mode": "queue", "from": "dev_computer" },
                            },
                            {
                                "id": "req_2",
                            "endpoint": "chats/send",
                            "body": { "path": THREAD_PATH, "text": "zajęty", "from": "dev_computer" },
                        },
                        {
                            "id": "req_3",
                            "endpoint": "chats/stop",
                            "body": { "path": THREAD_PATH, "from": "dev_computer" },
                            },
                            { "id": "req_4", "endpoint": "chats/erase", "body": {} },
                    ],
                }),
            )
        }
        _ => (404, api_error_body("not_found", "Not found")),
    });
    let app = Arc::new(FakePhoneApp::default());
    *app.hosts.lock().unwrap() = vec![host.device("dev_nixos", "nixos")];
    let _publisher = RunningPublisher::start(&app, test_timings());

    let done = wait_for("every request answered", || {
        let done = host.asked("POST", "devices/done");
        (done.len() == 4).then_some(done)
    });
    // Each request ran as the phone's own user's would: the handler of its endpoint, with
    // the body the computer sent — without who sent it.
    let calls = app.calls.lock().unwrap().clone();
    assert_eq!(
        calls,
        vec![
            (
                "chatSend".to_owned(),
                json!({ "path": THREAD_PATH, "text": "Dopisz mąkę i jajka", "mode": "queue" })
            ),
            (
                "chatSend".to_owned(),
                json!({ "path": THREAD_PATH, "text": "zajęty" })
            ),
            ("chatStop".to_owned(), json!({ "path": THREAD_PATH })),
        ]
    );
    // The host hears what came of each: done with the conversation's path (not the whole
    // thread the handler answered with), refused in the handler's words, or no such request.
    assert_eq!(
        done[0].body,
        json!({ "id": "req_1", "ok": true, "result": { "path": THREAD_PATH } })
    );
    assert_eq!(done[0].auth, "Bearer bat_phone_token");
    assert_eq!(
        done[1].body,
        json!({
            "id": "req_2",
            "ok": false,
            "code": "busy",
            "message": "A turn is already running in this conversation",
        })
    );
    assert_eq!(
        done[2].body,
        json!({ "id": "req_3", "ok": true, "result": { "path": THREAD_PATH, "stopped": true } })
    );
    assert_eq!(
        done[3].body,
        json!({ "id": "req_4", "ok": false, "code": "not_found", "message": "No such request here" })
    );

    // What the phone did shows in its conversations: published again, and the inbox asked
    // again after the answer.
    wait_for("a publication after the requests", || {
        (host.asked("POST", "devices/publish").len() >= 2).then_some(())
    });
    wait_for("the next inbox poll", || {
        (host.asked("GET", "devices/inbox").len() >= 2).then_some(())
    });
}

#[test]
fn a_host_that_unpaired_the_device_or_let_its_pairing_run_out_is_asked_no_more() {
    // Unpaired (or the token ran out) before the first publication.
    let refusing = FakeHost::start(|_| {
        (
            401,
            api_error_body("unauthorized", "This device is not paired (any more)"),
        )
    });
    // Unpaired while the phone waits at its inbox.
    let unpairing = FakeHost::start(|request| match request.target.as_str() {
        "devices/publish" => (200, json!({ "watch": [] })),
        _ => (
            401,
            api_error_body("unpaired", "This device is not paired any more"),
        ),
    });
    let app = Arc::new(FakePhoneApp::default());
    *app.hosts.lock().unwrap() = vec![
        refusing.device("dev_refusing", "stary"),
        unpairing.device("dev_unpairing", "nixos"),
    ];
    let publisher = RunningPublisher::start(&app, test_timings());

    wait_for("both hosts refused the phone", || {
        (publisher.state_of("dev_refusing") == Some(PublishState::Unpaired)
            && publisher.state_of("dev_unpairing") == Some(PublishState::Unpaired))
        .then_some(())
    });
    assert_eq!(refusing.asked("POST", "devices/publish").len(), 1);
    assert_eq!(
        refusing.asked("GET", "devices/inbox").len(),
        0,
        "no inbox without a publication the host took"
    );
    let status = publisher
        .shared
        .links()
        .iter()
        .find(|l| l.host.id == "dev_unpairing")
        .map(|l| l.dto())
        .unwrap();
    assert_eq!(status.state, "unpaired");
    assert_eq!(
        status.error.as_deref(),
        Some("This device is not paired any more")
    );

    // The conversations change, time passes: neither host hears of the phone again.
    let (published, polled) = (
        unpairing.asked("POST", "devices/publish").len(),
        unpairing.asked("GET", "devices/inbox").len(),
    );
    app.revision.store(5, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(refusing.asked("POST", "devices/publish").len(), 1);
    assert_eq!(unpairing.asked("POST", "devices/publish").len(), published);
    assert_eq!(unpairing.asked("GET", "devices/inbox").len(), polled);
    assert_eq!(app.calls.lock().unwrap().len(), 0);

    // Paired again (another token): published anew.
    let mut again = refusing.device("dev_refusing", "stary");
    again.token = "bat_new_token".to_owned();
    *app.hosts.lock().unwrap() = vec![again];
    wait_for("the publication with the new pairing", || {
        refusing
            .asked("POST", "devices/publish")
            .iter()
            .any(|r| r.auth == "Bearer bat_new_token")
            .then_some(())
    });
    assert_eq!(publisher.shared.links().len(), 1);
}

#[test]
fn an_older_host_and_one_not_reached_are_tried_again_without_an_inbox() {
    let old = FakeHost::start(|_| (404, api_error_body("not_found", "Not found")));
    let failing = FakeHost::start(|_| (500, api_error_body("failed", "Disk full")));
    let app = Arc::new(FakePhoneApp::default());
    *app.hosts.lock().unwrap() = vec![
        old.device("dev_old", "stary"),
        failing.device("dev_failing", "pełny"),
    ];
    let publisher = RunningPublisher::start(&app, test_timings());

    wait_for("the failing host is tried again", || {
        (failing.asked("POST", "devices/publish").len() >= 3).then_some(())
    });
    assert_eq!(
        publisher.state_of("dev_failing"),
        Some(PublishState::Offline)
    );
    assert_eq!(publisher.state_of("dev_old"), Some(PublishState::OldHost));
    // An older host is asked again much later (10 minutes), not with every change.
    app.revision.store(9, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(old.asked("POST", "devices/publish").len(), 1);
    assert_eq!(old.asked("GET", "devices/inbox").len(), 0);
    assert_eq!(failing.asked("GET", "devices/inbox").len(), 0);
}

#[test]
fn a_host_lists_the_devices_that_publish_through_it_with_their_threads() {
    let now = iso_ms(current_utc_ms());
    let devices = json!({
        "you": "dev_me",
        "devices": [
            { "id": "host", "name": "nixos", "kind": "computer", "scopes": ["see", "steer", "start"] },
            { "id": "dev_me", "name": "Ten laptop", "kind": "computer", "lastSeen": now, "scopes": ["see", "steer", "start"] },
            { "id": "dev_phone", "name": "Pixel Żanety", "kind": "phone", "active": true, "lastSeen": now, "features": ["chats"], "scopes": ["see", "steer"] },
                { "id": "dev_tablet", "name": "Tablet", "kind": "phone", "active": false, "lastSeen": now, "scopes": ["see", "steer", "start"] },
            { "id": "dev_hidden", "name": "Cudzy", "kind": "browser", "lastSeen": now, "scopes": [] },
            { "id": "dev_gone", "name": "Odparowany", "kind": "phone", "lastSeen": now, "scopes": ["see"] },
        ],
    });
    let host = FakeHost::start(move |request| {
        let target = request.target.as_str();
        if target == "info" {
            return (
                200,
                json!({ "protocol": 1, "host": "nixos", "features": ["chats", "devices"], "agents": [] }),
            );
        }
        if target == "devices" {
            return (200, devices.clone());
        }
        if target == "projects" {
            return (200, json!({ "projects": [] }));
        }
        if target.starts_with("chats?") && target.contains("device=dev_phone") {
            let mut chats = json!({
                "revision": 12,
                "chats": [{
                    "path": THREAD_PATH,
                    "name": "Zakupy na święta — żółć",
                    "partnerName": "Assistant",
                    "state": "asking",
                    "question": "Dopisać masło?",
                    "messages": 4,
                }],
                "agents": [{ "id": "", "name": "Assistant", "running": 0 }],
            });
            if target.contains("path=AI%2Fthread--zakupy.md") {
                chats["detail"] = json!({
                    "path": THREAD_PATH,
                    "state": "asking",
                    "question": { "text": "Dopisać masło?", "options": ["Tak", "Nie"] },
                    "messages": 4,
                });
            }
            return (200, chats);
        }
        if target.starts_with("chats?") && target.contains("device=dev_tablet") {
            return (200, json!({ "revision": 1, "chats": [] }));
        }
        if target.starts_with("chats?") && target.contains("device=dev_gone") {
            return (
                404,
                api_error_body("no_device", "No such device publishes here"),
            );
        }
        if target.starts_with("chats?") {
            return (200, json!({ "revision": 3, "chats": [] }));
        }
        (404, api_error_body("not_found", "Not found"))
    });
    let dev = host.device("dev_nixos", "nixos");
    let watch = RemoteWatch::new(Some("dev_nixos~dev_phone"), Some(THREAD_PATH));
    assert_eq!(
        watch.as_ref().and_then(|w| w.published_on("dev_nixos")),
        Some(("dev_phone".to_owned(), THREAD_PATH.to_owned()))
    );
    let listed = tauri::async_runtime::block_on(fetch_host_with_published(dev, watch));

    let ids: Vec<&str> = listed.iter().map(|d| d.device_id.as_str()).collect();
    assert_eq!(
        ids,
        vec!["dev_nixos", "dev_nixos~dev_phone", "dev_nixos~dev_tablet"],
        "the host, then what publishes through it: not the host again, not this device \
         (`you`), not one it may not see, not one unpaired meanwhile"
    );
    assert!(listed[0].via_device_id.is_none());
    assert!(
        listed[0].detail.is_none(),
        "the host's own app is not watched"
    );

    let phone = &listed[1];
    assert_eq!(phone.name, "Pixel Żanety");
    assert_eq!(phone.via_device_id.as_deref(), Some("dev_nixos"));
    assert_eq!(phone.via_name.as_deref(), Some("nixos"));
    assert_eq!(phone.kind.as_deref(), Some("phone"));
    assert_eq!(phone.connection.as_deref(), Some("online"));
    assert_eq!(phone.last_seen.as_deref(), Some(now.as_str()));
    assert_eq!(phone.can_steer, Some(true));
    assert_eq!(phone.can_start, Some(false));
    assert!(phone.online && phone.app_available);
    assert_eq!(phone.revision, 12);
    assert_eq!(phone.chats.len(), 1);
    assert_eq!(phone.chats[0].name, "Zakupy na święta — żółć");
    assert_eq!(phone.chats[0].state, "asking");
    assert_eq!(phone.agents[0].name, "Assistant");
    let detail = phone.detail.as_ref().expect("the followed thread's detail");
    assert_eq!(
        detail.question.as_ref().map(|q| q.options.clone()),
        Some(vec!["Tak".to_owned(), "Nie".to_owned()])
    );
    // The host was asked for that device's conversations, the followed one named.
    let asked = host.asked("GET", "chats");
    assert!(
        asked
            .iter()
            .any(|r| r.target
                == "chats?since=-1&wait=0&path=AI%2Fthread--zakupy.md&device=dev_phone"),
        "{asked:?}"
    );

    let tablet = &listed[2];
    assert_eq!(
        tablet.connection.as_deref(),
        Some("asleep"),
        "it went to the background"
    );
    assert_eq!(tablet.can_start, Some(true));
    assert!(tablet.chats.is_empty());
}

#[test]
fn a_published_thread_is_followed_and_steered_through_its_host() {
    let host = FakeHost::start(|request| {
        let target = request.target.as_str();
        if target.starts_with("chats?") {
            // A long poll of the phone's conversation, answered when the phone publishes.
            std::thread::sleep(Duration::from_millis(100));
            return (
                200,
                json!({
                    "revision": 13,
                    "chats": [{ "path": THREAD_PATH, "name": "Zakupy", "state": "running", "messages": 5 }],
                    "detail": { "path": THREAD_PATH, "state": "running", "partial": "Dopisuję masło…", "messages": 5 },
                }),
            );
        }
        if target.starts_with("chats/page") {
            return (
                200,
                json!({
                    "path": THREAD_PATH,
                    "text": "---\ntasks: ignore\n---\n- 🧑 Zrób listę zakupów na święta\n- 🤖 Masło, mąka i żurawina.\n"
                }),
            );
        }
        if target == "chats/stop" {
            return (
                504,
                api_error_body(
                    "device_asleep",
                    "The device did not answer: it may be asleep",
                ),
            );
        }
        (200, json!({ "done": true, "path": THREAD_PATH }))
    });
    let (host_id, relay) = split_remote_device_id(" dev_nixos~dev_phone ").unwrap();
    assert_eq!((host_id, relay), ("dev_nixos", Some("dev_phone")));
    let target = RemoteTarget {
        host: host.device(host_id, "nixos"),
        relay: relay.map(str::to_owned),
    };
    assert_eq!(target.device_id(), "dev_nixos~dev_phone");

    // Following: the host's long poll for that device AND its transcript relayed via
    // `GET chats/page?path=...&device=dev_phone` (no vault-sync dependency).
    let snapshot = tauri::async_runtime::block_on(read_remote_thread(
        &target,
        THREAD_PATH,
        Some(12),
        Some(5),
        Some(true),
    ))
    .unwrap();
    assert_eq!(snapshot.device_id, "dev_nixos~dev_phone");
    assert_eq!(snapshot.revision, 13);
    assert_eq!(
        snapshot.detail.as_ref().map(|d| d.partial.as_str()),
        Some("Dopisuję masło…")
    );
    assert_eq!(snapshot.chat.as_ref().map(|c| c.messages), Some(5));
    assert!(snapshot.page_loaded);
    assert_eq!(snapshot.messages.len(), 2);
    assert_eq!(snapshot.messages[0].text, "Zrób listę zakupów na święta");
    assert_eq!(snapshot.messages[1].text, "Masło, mąka i żurawina.");
    assert_eq!(
        host.asked("GET", "chats")[0].target,
        "chats?since=12&wait=5&path=AI%2Fthread--zakupy.md&device=dev_phone"
    );
    assert_eq!(
        host.asked("GET", "chats/page")[0].target,
        "chats/page?path=AI%2Fthread--zakupy.md&device=dev_phone"
    );

    // When `include_page` is false, `chats/page` is skipped while live detail still updates.
    let bare = tauri::async_runtime::block_on(read_remote_thread(
        &target,
        THREAD_PATH,
        None,
        None,
        Some(false),
    ))
    .unwrap();
    assert!(!bare.page_loaded && bare.messages.is_empty());
    assert_eq!(host.asked("GET", "chats/page").len(), 1);

    // Steering names the device: the host hands the request to its inbox.
    let client = build_no_redirect_http_client(5, 10).unwrap();
    let mut body = serde_json::Map::new();
    body.insert("path".to_owned(), json!(THREAD_PATH));
    body.insert("text".to_owned(), json!("Jeszcze masło"));
    target.name_in(&mut body);
    let (status, _) = tauri::async_runtime::block_on(http_post_json_bounded(
        &client,
        &endpoint_url(&target.host.url, "chats/send"),
        &target.host.token,
        &Value::Object(body),
        10,
    ))
    .unwrap();
    assert_eq!(status, 200);
    assert_eq!(
        host.asked("POST", "chats/send")[0].body,
        json!({ "path": THREAD_PATH, "text": "Jeszcze masło", "device": "dev_phone" })
    );
    // A phone asleep: the host's words reach the user.
    let (status, refused) = tauri::async_runtime::block_on(http_post_json_bounded(
        &client,
        &endpoint_url(&target.host.url, "chats/stop"),
        &target.host.token,
        &target.named(json!({ "path": THREAD_PATH })),
        10,
    ))
    .unwrap();
    assert_eq!(
        host.asked("POST", "chats/stop")[0].body,
        json!({ "path": THREAD_PATH, "device": "dev_phone" })
    );
    assert_eq!(
        extract_api_error_message(status, &refused),
        (
            "device_asleep".to_owned(),
            "The device did not answer: it may be asleep".to_owned()
        )
    );

    // A host's own thread is asked as before: no device named.
    let own = RemoteTarget {
        host: target.host.clone(),
        relay: None,
    };
    assert_eq!(own.device_id(), "dev_nixos");
    assert_eq!(
        own.named(json!({ "path": THREAD_PATH })),
        json!({ "path": THREAD_PATH })
    );
    assert_eq!(
        own.chats_endpoint("chats?since=-1".to_owned()),
        "chats?since=-1"
    );
    // Ids that are no device's are refused before anything is sent.
    assert!(split_remote_device_id("dev_nixos~").is_err());
    assert!(split_remote_device_id("~dev_phone").is_err());
    assert!(split_remote_device_id("dev_nixos~dev phone&x=1").is_err());
    assert!(split_remote_device_id("  ").is_err());
    assert_eq!(
        split_remote_device_id("self~dev_phone").unwrap(),
        ("self", Some("dev_phone"))
    );
}

#[test]
fn phone_publisher_answers_chats_page_delete_and_rename_with_page_size_limit() {
    struct PagePhoneApp {
        page_text: String,
    }
    impl PublisherApp for PagePhoneApp {
        fn hosts(&self) -> Vec<PersistedAcpDevice> {
            Vec::new()
        }
        fn revision(&self) -> u64 {
            1
        }
        fn live(&self, _watch_path: Option<&str>) -> Value {
            json!({ "revision": 1, "chats": [], "agents": [] })
        }
        fn call(&self, method: &str, params: &Value) -> Result<Value, (String, String)> {
            match method {
                "chatRead" => Ok(json!({
                    "path": params["path"],
                    "text": self.page_text,
                    "thread": { "id": "secret-internal" },
                    "messages": [],
                })),
                "chatDelete" => Ok(json!({
                    "path": params["path"],
                    "deleted": true,
                })),
                "chatRename" => Ok(json!({
                    "path": params["path"],
                    "title": params["title"],
                })),
                other => Err(("not_found".to_owned(), format!("unexpected {other}"))),
            }
        }
    }

    // Large transcript (> MAX_INBOX_RESULT_BYTES = 8 KiB, <= MAX_REMOTE_PAGE_BYTES = 512 KiB).
    let big_transcript = format!(
        "---\ntasks: ignore\n---\n- 🧑 Zażółć gęślą jaźń\n- 🤖 {}\n",
        "żółw ".repeat(3_000)
    );
    assert!(big_transcript.len() > MAX_INBOX_RESULT_BYTES);
    assert!(big_transcript.len() < MAX_REMOTE_PAGE_BYTES);
    let app = PagePhoneApp {
        page_text: big_transcript.clone(),
    };

    let page_ans = answer_inbox_request(
        &app,
        "dev_nixos",
        &InboxItem {
            id: "req_page".to_owned(),
            endpoint: "chats/page".to_owned(),
            body: json!({ "path": THREAD_PATH, "from": "dev_laptop" }),
        },
    );
    assert!(page_ans.ok);
    assert_eq!(page_ans.result["path"], THREAD_PATH);
    assert_eq!(page_ans.result["text"], big_transcript);
    assert!(
        page_ans.result.get("thread").is_none(),
        "internal thread object must not leak through inbox result"
    );

    // `report_inbox_done` for `chats/page` accepts results up to MAX_INBOX_PAGE_RESULT_BYTES!
    let host = FakeHost::start(|_| (200, json!({ "ok": true })));
    let dev = host.device("dev_host", "nixos");
    let client = build_no_redirect_http_client(5, 10).unwrap();
    let reported = tauri::async_runtime::block_on(report_inbox_done(
        &client,
        &dev,
        "req_page",
        "chats/page",
        &page_ans,
    ));
    assert!(matches!(reported, HostAnswer::Ok(_)));
    let posted = host.asked("POST", "devices/done");
    assert_eq!(posted.len(), 1);
    assert_eq!(posted[0].body["result"]["text"], big_transcript);

    // Oversized transcript (> MAX_REMOTE_PAGE_BYTES) is refused explicitly with `too_large`.
    let oversized_app = PagePhoneApp {
        page_text: "a".repeat(MAX_REMOTE_PAGE_BYTES + 16),
    };
    let too_large = answer_inbox_request(
        &oversized_app,
        "dev_nixos",
        &InboxItem {
            id: "req_big".to_owned(),
            endpoint: "chats/page".to_owned(),
            body: json!({ "path": THREAD_PATH }),
        },
    );
    assert!(!too_large.ok);
    assert_eq!(too_large.code, "too_large");

    // Transcript under raw MAX_REMOTE_PAGE_BYTES whose JSON-escaped payload exceeds
    // MAX_INBOX_PAGE_RESULT_BYTES (e.g. heavy newline escaping) must also return `too_large`
    // rather than silently dropping `result` in `report_inbox_done`.
    let escaped_oversized_app = PagePhoneApp {
        page_text: "\n".repeat(MAX_REMOTE_PAGE_BYTES - 1024),
    };
    let escaped_too_large = answer_inbox_request(
        &escaped_oversized_app,
        "dev_nixos",
        &InboxItem {
            id: "req_big_escaped".to_owned(),
            endpoint: "chats/page".to_owned(),
            body: json!({ "path": THREAD_PATH }),
        },
    );
    assert!(!escaped_too_large.ok);
    assert_eq!(escaped_too_large.code, "too_large");

    // `chats/delete` and `chats/rename` return `{path, deleted}` and `{path, title}`.
    let del_ans = answer_inbox_request(
        &app,
        "dev_nixos",
        &InboxItem {
            id: "req_del".to_owned(),
            endpoint: "chats/delete".to_owned(),
            body: json!({ "path": THREAD_PATH }),
        },
    );
    assert!(del_ans.ok);
    assert_eq!(del_ans.result["deleted"], true);

    let ren_ans = answer_inbox_request(
        &app,
        "dev_nixos",
        &InboxItem {
            id: "req_ren".to_owned(),
            endpoint: "chats/rename".to_owned(),
            body: json!({ "path": THREAD_PATH, "title": "Nowa nazwa żółwia" }),
        },
    );
    assert!(ren_ans.ok);
    assert_eq!(ren_ans.result["title"], "Nowa nazwa żółwia");
}

use super::*;

const PNG_BYTES: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
const JPEG_BYTES: &[u8] = b"\xff\xd8\xff\xe0\0\x10JFIF\0\x01";
const SVG_BYTES: &[u8] =
    b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>";

fn picture_input(name: &str, bytes: &[u8]) -> RemotePictureInput {
    RemotePictureInput {
        name: name.to_owned(),
        data: base64::encode(bytes),
    }
}

#[test]
fn a_message_goes_to_its_host_with_its_pictures_or_is_refused_before_it_leaves() {
    let _isolated = brulion_tr::isolate_thread();
    let host = FakeHost::start(|request| {
        if request.target != "chats/send" {
            return (404, api_error_body("not_found", "Not found"));
        }
        match request.body["text"].as_str() {
            Some("odrzuć") => (
                400,
                api_error_body("bad_pictures", "a picture is a PNG, JPEG, WebP or GIF file"),
            ),
            Some("za dużo") => (413, json!("The request body is too large")),
            Some("zajęty") => (
                409,
                api_error_body("busy", "A turn is already running in this conversation"),
            ),
            _ => (200, json!({ "path": THREAD_PATH })),
        }
    });
    let own = RemoteTarget {
        host: host.device("dev_nixos", "nixos"),
        relay: None,
    };
    let send = |text: &str, mode: Option<&str>, pictures: &[RemotePictureInput]| {
        tauri::async_runtime::block_on(send_remote_message(
            &own,
            THREAD_PATH,
            plain(text),
            mode,
            pictures,
        ))
        .map_err(|failure| failure.text("nixos", "nixos"))
    };

    // Text alone: the request as it always was — no `pictures` named.
    assert!(send("Jeszcze masło", None, &[]).unwrap().ok);
    // With pictures, queued: each by its name and its bytes in base64; one called after
    // another format goes named after what it is.
    let pictures = [
        picture_input("Paragon żabki.jpg", JPEG_BYTES),
        picture_input("C:\\Zdjęcia\\zrzut ekranu.png", JPEG_BYTES),
        picture_input("ekran.PNG", PNG_BYTES),
    ];
    assert!(send("Co tu widać?", Some("queue"), &pictures).unwrap().ok);
    // Pictures alone are a message.
    assert!(send("", None, &pictures[..1]).unwrap().ok);
    let asked = host.asked("POST", "chats/send");
    assert_eq!(asked.len(), 3);
    assert_eq!(asked[0].auth, "Bearer bat_phone_token");
    assert_eq!(
        asked[0].body,
        json!({ "path": THREAD_PATH, "text": "Jeszcze masło" })
    );
    assert_eq!(
        asked[1].body,
        json!({
            "path": THREAD_PATH,
            "text": "Co tu widać?",
            "mode": "queue",
            "pictures": [
                { "name": "Paragon żabki.jpg", "data": base64::encode(JPEG_BYTES) },
                { "name": "zrzut ekranu.jpg", "data": base64::encode(JPEG_BYTES) },
                { "name": "ekran.PNG", "data": base64::encode(PNG_BYTES) },
            ],
        })
    );
    assert_eq!(
        asked[2].body,
        json!({
            "path": THREAD_PATH,
            "text": "",
            "pictures": [{ "name": "Paragon żabki.jpg", "data": base64::encode(JPEG_BYTES) }],
        })
    );

    // What the host would refuse does not leave: said as the host says it.
    let large = {
        let mut bytes = PNG_BYTES.to_vec();
        bytes.resize(brulion_acp::MAX_REMOTE_PICTURE_BYTES + 1, b'x');
        bytes
    };
    let nine: Vec<RemotePictureInput> = (0..9)
        .map(|i| picture_input(&format!("a{i}.png"), PNG_BYTES))
        .collect();
    let refused: Vec<(&str, Vec<RemotePictureInput>)> = vec![
        ("a drawing", vec![picture_input("a.svg", SVG_BYTES)]),
        (
            "a drawing called a picture",
            vec![picture_input("a.png", SVG_BYTES)],
        ),
        (
            "a page called a picture",
            vec![picture_input("a.jpg", b"<!DOCTYPE html><html></html>")],
        ),
        ("a script", vec![picture_input("skrypt.sh", PNG_BYTES)]),
        ("too large", vec![picture_input("a.png", &large)]),
        ("too many", nine),
        (
            "no base64",
            vec![RemotePictureInput {
                name: "a.png".to_owned(),
                data: "!!!*".to_owned(),
            }],
        ),
    ];
    for (what, pictures) in refused {
        let error = send("Co tu widać?", None, &pictures).unwrap_err();
        assert!(error.starts_with("bad_pictures: "), "{what}: {error}");
    }
    assert_eq!(
        send("  ", None, &[]).unwrap_err(),
        "Message text cannot be empty"
    );
    assert_eq!(host.asked("POST", "chats/send").len(), 3);

    // The host's own refusal of pictures — or of a body larger than it reads — is told
    // apart from any other.
    let picture = [picture_input("a.png", PNG_BYTES)];
    assert_eq!(
        send("odrzuć", None, &picture).unwrap_err(),
        "bad_pictures: a picture is a PNG, JPEG, WebP or GIF file"
    );
    assert!(
        send("za dużo", None, &picture)
            .unwrap_err()
            .starts_with("bad_pictures: ")
    );
    assert_eq!(
        send("zajęty", None, &picture).unwrap_err(),
        "The agent on “nixos” is still working in this thread. Queue the message, or wait until it is done."
    );
    assert_eq!(
        send("za dużo", None, &[]).unwrap_err(),
        "“nixos” refused the message: HTTP 413"
    );

    // A device that publishes through the host takes none: nothing is asked of the host.
    let relayed = RemoteTarget {
        host: own.host.clone(),
        relay: Some("dev_phone".to_owned()),
    };
    let before = host.asked("POST", "chats/send").len();
    let error = tauri::async_runtime::block_on(send_remote_message(
        &relayed,
        THREAD_PATH,
        plain("Co tu widać?"),
        None,
        &picture,
    ))
    .unwrap_err()
    .text("nixos", "Pixel Żanety");
    assert!(error.starts_with("bad_pictures: "), "{error}");
    assert_eq!(host.asked("POST", "chats/send").len(), before);
    // (Its text goes as before, the device named.)
    assert_eq!(
        Value::Object(
            remote_send_body(
                &relayed,
                THREAD_PATH,
                &plain("Jeszcze masło"),
                Some("steer"),
                &[]
            )
            .unwrap()
        ),
        json!({ "path": THREAD_PATH, "text": "Jeszcze masło", "mode": "steer", "device": "dev_phone" })
    );
}

#[test]
fn a_message_or_start_not_taken_says_why_in_the_users_language() {
    let _isolated = brulion_tr::isolate_thread();
    brulion_tr::set_translator(brulion_tr::catalog_translator("pl"));
    const PROMPT: &str = "Popraw testy żółwia";
    let answers: Vec<(u16, Value, &str)> = vec![
        (0, no_answer(), "Utracono połączenie z „nixos”."),
        (
            401,
            api_error_body("unauthorized", "Pair this device"),
            "„nixos” nie przyjmuje już tego urządzenia. Sparuj je ponownie.",
        ),
        (
            503,
            api_error_body("app_unavailable", "The app does not answer"),
            "Brulion na „nixos” nie odpowiada. Sprawdź, czy jest uruchomiony.",
        ),
        (
            502,
            api_error_body("failed", "Agent  się\nzepsuł"),
            "„nixos” odrzucił wiadomość: Agent się zepsuł",
        ),
        (
            400,
            api_error_body("bad_request", "bat_phone_token is refused"),
            "„nixos” odrzucił wiadomość: HTTP 400",
        ),
        (
            400,
            api_error_body("bad_request", "Not taken: Popraw testy żółwia"),
            "„nixos” odrzucił wiadomość: HTTP 400",
        ),
        (
            502,
            json!("Bad gateway"),
            "„nixos” odrzucił wiadomość: HTTP 502",
        ),
    ];
    let text_of = |host: &FakeHost, is_start: bool| {
        let target = RemoteTarget {
            host: host.device("dev_nixos", "nixos"),
            relay: None,
        };
        let failure = if is_start {
            tauri::async_runtime::block_on(start_remote_thread(
                &target,
                start_of(plain(PROMPT), false),
            ))
            .unwrap_err()
        } else {
            tauri::async_runtime::block_on(send_remote_message(
                &target,
                THREAD_PATH,
                plain(PROMPT),
                None,
                &[],
            ))
            .unwrap_err()
        };
        failure.text("nixos", "nixos")
    };
    for (status, body, want) in answers {
        let host = FakeHost::start(move |_| (status, body.clone()));
        assert_eq!(text_of(&host, false), want);
        assert_eq!(text_of(&host, true), want);
    }

    // Nobody listens there.
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let gone = FakeHost {
        url: format!("http://127.0.0.1:{port}"),
        log: Arc::default(),
    };
    let want = "Nie udało się połączyć z „nixos”. Wiadomość nie została wysłana.";
    assert_eq!(text_of(&gone, false), want);
    assert_eq!(text_of(&gone, true), want);

    // A host whose answer names no thread.
    let odd = FakeHost::start(|_| (200, json!({})));
    assert_eq!(
        text_of(&odd, true),
        "Brulion na „nixos” jest za stary albo za nowy dla tego. Zaktualizuj oba."
    );
}

fn start_of(message: RemoteMessage<'_>, create_worktree: bool) -> RemoteStart<'_> {
    RemoteStart {
        message,
        project: Some("sklep"),
        partner: Some("acp:claude"),
        worktree: None,
        branch: Some("main"),
        create_worktree,
    }
}

#[test]
fn a_message_and_a_start_carry_their_id_to_the_host() {
    const ID: &str = "0123456789abcdef";
    let host = FakeHost::start(|request| match request.target.as_str() {
        "projects/sklep/worktrees" => (
            201,
            json!({ "folder": "/drzewa/sklep/rabat", "branch": "brulion/rabat" }),
        ),
        _ => (200, json!({ "path": THREAD_PATH })),
    });
    let target = RemoteTarget {
        host: host.device("dev_nixos", "nixos"),
        relay: None,
    };
    let message = |id| RemoteMessage {
        text: "Dodaj rabat — żółć",
        id: Some(id),
    };
    tauri::async_runtime::block_on(send_remote_message(
        &target,
        THREAD_PATH,
        message(ID),
        None,
        &[],
    ))
    .unwrap();
    assert_eq!(host.asked("POST", "chats/send")[0].body["id"], ID);

    let started =
        tauri::async_runtime::block_on(start_remote_thread(&target, start_of(message(ID), true)))
            .unwrap();
    assert_eq!(started.path, THREAD_PATH);
    assert_eq!(started.worktree.as_deref(), Some("/drzewa/sklep/rabat"));
    assert_eq!(started.branch.as_deref(), Some("brulion/rabat"));
    assert_eq!(
        host.asked("POST", "projects/sklep/worktrees")[0].body,
        json!({ "title": "Dodaj rabat — żółć", "base": "main", "id": ID })
    );
    assert_eq!(
        host.asked("POST", "chats/start")[0].body,
        json!({
            "text": "Dodaj rabat — żółć",
            "project": "sklep",
            "partner": "acp:claude",
            "worktree": "/drzewa/sklep/rabat",
            "branch": "brulion/rabat",
            "id": ID,
        })
    );

    // An id that is none does not leave.
    let failure = tauri::async_runtime::block_on(send_remote_message(
        &target,
        THREAD_PATH,
        message("krótki"),
        None,
        &[],
    ))
    .unwrap_err();
    assert!(matches!(failure, SendFailure::Invalid(_)), "{failure:?}");
    assert_eq!(host.asked("POST", "chats/send").len(), 1);
}

#[test]
fn an_inbox_request_with_an_id_names_who_asked_through_which_host() {
    let app = FakePhoneApp::default();
    let ask = |host: &str, endpoint: &str, body: Value| {
        answer_inbox_request(
            &app,
            host,
            &InboxItem {
                id: "req_1".to_owned(),
                endpoint: endpoint.to_owned(),
                body,
            },
        );
        app.calls.lock().unwrap().pop().unwrap().1
    };
    let message =
        json!({ "path": THREAD_PATH, "text": "Kup ser", "from": "dev_laptop", "id": "0123456789" });
    assert_eq!(
        ask("dev_nixos", "chats/send", message),
        json!({ "path": THREAD_PATH, "text": "Kup ser", "from": "dev_nixos/dev_laptop", "id": "0123456789" })
    );
    let start = json!({ "text": "Kup ser", "from": "dev_laptop", "id": "0123456789" });
    assert_eq!(ask("self", "chats/start", start)["from"], "self/dev_laptop");
    // Without one, and for anything else, the handlers are not told who asked.
    let plain = json!({ "path": THREAD_PATH, "text": "Kup ser", "from": "dev_laptop" });
    assert!(ask("dev_nixos", "chats/send", plain).get("from").is_none());
}

#[test]
fn a_start_and_a_message_asked_again_under_their_id_are_done_once() {
    let dir = tempfile::tempdir().unwrap();
    let app = app_with_a_notebook(dir.path());
    let app = app.handle();
    let ask =
        |from: &str| json!({ "text": "Zrób listę — żółty ser", "id": "start-0001", "from": from });

    let first = host_chat_start(app, &ask("dev_laptop")).unwrap();
    let again = host_chat_start(app, &ask("dev_laptop")).unwrap();
    assert_eq!(first["path"], again["path"]);
    assert_eq!(load_saved_threads(app).len(), 1);
    // The same id of another device is that device's.
    let other = host_chat_start(app, &ask("dev_telefon")).unwrap();
    assert_ne!(first["path"], other["path"]);
    assert_eq!(load_saved_threads(app).len(), 2);

    let path = first["path"].as_str().unwrap().to_owned();
    let sent_of = |text: &str| {
        load_saved_threads(app)
            .iter()
            .flat_map(|t| &t.messages)
            .filter(|m| m.role == AgentMessageRole::User && m.text == text)
            .count()
    };
    let message = |mode: &str| {
        json!({
            "path": path, "text": "Jeszcze masło", "mode": mode,
            "id": "send-0001", "from": "dev_laptop",
        })
    };
    // (Its mode may be another one by the time it is sent again.)
    for mode in ["now", "queue"] {
        assert_eq!(host_chat_send(app, &message(mode)).unwrap()["path"], path);
    }
    assert_eq!(sent_of("Jeszcze masło"), 1);

    // One that failed did nothing: it goes under the same id once it can.
    let mut lost = message("now");
    lost["id"] = json!("send-0002");
    lost["text"] = json!("I mąkę");
    lost["path"] = json!("AI/thread--nie-ma.md");
    assert_eq!(
        host_chat_send(app, &lost).unwrap_err().0,
        control_error::NOT_FOUND
    );
    lost["path"] = json!(path);
    host_chat_send(app, &lost).unwrap();
    assert_eq!(sent_of("I mąkę"), 1);

    // No id is taken for one: neither done nor remembered.
    for bad in [
        json!("krótki"),
        json!("../../ucieczka"),
        json!("a".repeat(65)),
        json!(7),
    ] {
        let mut odd = message("now");
        odd["id"] = bad;
        assert_eq!(
            host_chat_send(app, &odd).unwrap_err().0,
            control_error::BAD_PARAMS
        );
    }
    assert_eq!(sent_of("Jeszcze masło"), 1);
}

#[test]
fn a_threads_pictures_are_told_from_its_text_and_read_from_its_host() {
    const PICTURE: &str = "assets/chat-0123456789abcdef-Paragon żabki.jpg";
    const DRAWING: &str = "assets/chat-0123456789abcdef-rysunek.png";

    // The page of a thread: a message's pictures apart from its text.
    let page = format!(
        "---\ntasks: ignore\n---\n{}{}{}",
        format_message(
            ChatRole::User,
            &with_chat_pictures(
                "Co tu widać?\nI ile to kosztowało?",
                &[PICTURE, "Załączniki/chat-fedcba9876543210-ekran.png"]
            ),
            "\n",
            None,
            "en"
        ),
        format_message(ChatRole::Assistant, "Paragon z Żabki.", "\n", None, "en"),
        format_message(
            ChatRole::User,
            &with_chat_pictures("", &[PICTURE]),
            "\n",
            None,
            "en"
        ),
    );
    let messages = parse_markdown_messages(&page);
    assert_eq!(messages.len(), 3, "{messages:?}");
    assert_eq!(messages[0].text, "Co tu widać?\nI ile to kosztowało?");
    assert_eq!(
        messages[0].pictures,
        vec![
            RemoteThreadPictureDto {
                path: PICTURE.to_owned(),
                name: "Paragon żabki.jpg".to_owned(),
            },
            RemoteThreadPictureDto {
                path: "Załączniki/chat-fedcba9876543210-ekran.png".to_owned(),
                name: "ekran.png".to_owned(),
            },
        ]
    );
    assert_eq!(messages[1].text, "Paragon z Żabki.");
    assert!(messages[1].pictures.is_empty());
    assert_eq!(messages[2].text, "");
    assert_eq!(messages[2].pictures.len(), 1);
    // A name as a camera or a screenshot gives it comes back from the page as it went in.
    let dated = format!(
        "assets/{}",
        chat_picture_file_name(
            "0123456789abcdef",
            "Zrzut ekranu 2026-12-15 10.30.45 (@jutro) ⏰.png"
        )
    );
    let page = format_message(
        ChatRole::User,
        &with_chat_pictures("", &[dated.as_str()]),
        "\n",
        None,
        "pl",
    );
    assert_eq!(
        parse_markdown_messages(&page)[0].pictures,
        vec![RemoteThreadPictureDto {
            name: "Zrzut ekranu 2026-12-15 10.30.45 (jutro).png".to_owned(),
            path: dated,
        }]
    );
    // (A message without pictures is serialized as it always was.)
    assert_eq!(
        serde_json::to_value(&messages[1]).unwrap(),
        json!({ "id": "remote-msg-2", "role": "assistant", "text": "Paragon z Żabki.", "timestamp": "" })
    );
    assert_eq!(
        serde_json::to_value(&messages[2]).unwrap()["pictures"],
        json!([{ "path": PICTURE, "name": "Paragon żabki.jpg" }])
    );
    // A message that waits its turn names its pictures in its line.
    assert_eq!(
        waiting_line(&with_chat_pictures("Co tu widać?", &[PICTURE])),
        "Co tu widać? (Paragon żabki.jpg)"
    );
    assert_eq!(
        waiting_line(&with_chat_pictures("", &[PICTURE])),
        "Paragon żabki.jpg"
    );
    assert_eq!(waiting_line("Jeszcze masło"), "Jeszcze masło");

    // Its bytes: asked of the host by the name the notebook keeps it under.
    let host = FakeHost::start(|request| {
        if request.target.contains("rysunek") {
            return (200, raw_body("image/png", SVG_BYTES));
        }
        if request.target.contains("brak") {
            return (
                404,
                api_error_body("not_found", "No such picture of a conversation here"),
            );
        }
        (200, raw_body("image/jpeg", JPEG_BYTES))
    });
    let own = RemoteTarget {
        host: host.device("dev_nixos", "nixos"),
        relay: None,
    };
    let fetch = |target: &RemoteTarget, path: &str| {
        tauri::async_runtime::block_on(fetch_remote_picture(target, path))
    };
    assert_eq!(
        fetch(&own, PICTURE).unwrap(),
        RemotePictureDto {
            path: PICTURE.to_owned(),
            mime_type: "image/jpeg".to_owned(),
            data: base64::encode(JPEG_BYTES),
        }
    );
    let asked = host.asked("GET", "chats/picture");
    assert_eq!(asked.len(), 1);
    assert_eq!(
        asked[0].target,
        "chats/picture?name=assets%2Fchat-0123456789abcdef-Paragon%20%C5%BCabki.jpg"
    );
    assert_eq!(asked[0].auth, "Bearer bat_phone_token");
    // What the host gives is taken for a picture only when it is one, whatever it is called.
    assert_eq!(
        fetch(&own, DRAWING).unwrap_err(),
        "The host's answer is no picture"
    );
    assert_eq!(
        fetch(&own, "assets/chat-0123456789abcdef-brak.png").unwrap_err(),
        "No such picture of a conversation here"
    );
    // Nothing but a conversation's picture is asked for at all.
    let before = host.asked("GET", "chats/picture").len();
    for path in [
        "assets/photo.png",
        "Notatka.md",
        "../chat-0123456789abcdef-a.png",
        ".brulion/chat-0123456789abcdef-a.png",
        "",
    ] {
        assert!(fetch(&own, path).is_err(), "{path:?}");
    }
    let relayed = RemoteTarget {
        host: own.host.clone(),
        relay: Some("dev_phone".to_owned()),
    };
    assert!(fetch(&relayed, PICTURE).is_err());
    assert_eq!(host.asked("GET", "chats/picture").len(), before);
}

#[test]
fn a_kept_picture_is_linked_for_an_agent_by_its_file_where_the_notebook_is_a_folder() {
    let path = "assets/chat-0123456789abcdef-Paragon żabki.jpg";
    assert_eq!(
        notebook_file_uri(Some("/home/jan/Notatki żółwia/"), path),
        "file:///home/jan/Notatki%20%C5%BC%C3%B3%C5%82wia/assets/chat-0123456789abcdef-Paragon%20%C5%BCabki.jpg"
    );
    assert_eq!(
        notebook_file_uri(
            Some("C:\\Users\\Jan\\Notes"),
            "assets/chat-0123456789abcdef-a.png"
        ),
        "file:///C:/Users/Jan/Notes/assets/chat-0123456789abcdef-a.png"
    );
    // (Android's document tree, no notebook: no link — the picture goes as a picture.)
    for root in [
        Some("content://com.android.externalstorage.documents/tree/primary%3ANotes"),
        Some("Notes"),
        Some(" "),
        None,
    ] {
        assert_eq!(notebook_file_uri(root, path), "", "{root:?}");
    }
}

//! Port of `tests/app/shell/tst_remote_control.cpp` + property tests.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_app_services::navigation::{Route, home_route, view_route};
use brulion_app_services::remotecontrol::{
    CONTROL_PROTOCOL_VERSION, CapturedPng, ControlReply, ControlRequest, ControlResponse,
    ControlTransport, FakeControlTransport, GrantScope, HookOutcome, MAX_EVENTS, RemoteControl,
    RemoteControlHost, RemoteControlInfo, RemoteControlOptions, UiGesture, UiItemId, UiNode,
    UiRect, WindowSnapshot, encode_response_line, error_code, method_allowed_for_scope,
    parse_request_line,
};
use brulion_host::Clock;
use brulion_host::testing::FixedClock;
use brulion_qtjson::{Object, Value, parse};
use brulion_webhook::{Body as HookBody, MAX_TEXT_BYTES};
use jiff::civil::{Date, date};
use proptest::prelude::*;

fn make_clock() -> Arc<FixedClock> {
    Arc::new(FixedClock::new(
        date(2026, 11, 22).at(10, 30, 0, 0),
        1_795_343_400_000,
    ))
}

struct FakeRcHost {
    status: String,
    ready: bool,
    open: bool,
    indexing: bool,
    setting: bool,
    route: Route,
    side_route: Route,
    side_visible: bool,
    window: Option<WindowSnapshot>,
    nodes: Vec<UiNode>,
    gestures: Vec<UiGesture>,
    info: RemoteControlInfo,
    quit_requested: bool,
    all_saved: bool,
    conflicts: Vec<String>,
    hooks: Vec<(String, HookBody)>,
    chat_calls: Vec<String>,
    opened_targets: Vec<String>,
    live_settings: Vec<(String, String)>,
    screenshot_bytes: Vec<u8>,
}

impl Default for FakeRcHost {
    fn default() -> Self {
        Self {
            status: "ready".to_owned(),
            ready: true,
            open: true,
            indexing: false,
            setting: false,
            route: home_route(),
            side_route: Route::new(),
            side_visible: false,
            window: Some(WindowSnapshot::default()),
            nodes: Vec::new(),
            gestures: Vec::new(),
            info: RemoteControlInfo::default(),
            quit_requested: false,
            all_saved: true,
            conflicts: Vec::new(),
            hooks: Vec::new(),
            chat_calls: Vec::new(),
            opened_targets: Vec::new(),
            live_settings: Vec::new(),
            screenshot_bytes: vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
        }
    }
}

impl RemoteControlHost for FakeRcHost {
    fn version(&self) -> String {
        "0.9.0".to_owned()
    }
    fn platform(&self) -> String {
        "linux".to_owned()
    }
    fn language(&self) -> String {
        "pl".to_owned()
    }
    fn app_status(&self) -> String {
        self.status.clone()
    }
    fn workspace_ready(&self) -> bool {
        self.ready
    }
    fn workspace_open(&self) -> bool {
        self.open
    }
    fn workspace_indexing(&self) -> bool {
        self.indexing
    }
    fn vault_root(&self) -> String {
        "/notes/Brulion".to_owned()
    }
    fn vault_name(&self) -> String {
        "Brulion".to_owned()
    }
    fn in_docs_vault(&self) -> bool {
        false
    }
    fn current_route(&self) -> Route {
        self.route.clone()
    }
    fn side_panel_route(&self) -> Route {
        self.side_route.clone()
    }
    fn side_panel_visible(&self) -> bool {
        self.side_visible
    }
    fn can_go_back(&self) -> bool {
        false
    }
    fn remote_control_setting(&self) -> bool {
        self.setting
    }
    fn theme_dark(&self) -> bool {
        true
    }
    fn theme_mode(&self) -> String {
        "dark".to_owned()
    }
    fn touch_ui(&self) -> bool {
        false
    }
    fn page_conflicts(&self) -> Vec<String> {
        self.conflicts.clone()
    }
    fn all_editors_saved(&self) -> bool {
        self.all_saved
    }

    fn report_remote_control_info(&mut self, info: RemoteControlInfo) {
        self.info = info;
    }

    fn navigate(&mut self, route: &Route, side: bool) {
        if side {
            self.side_route = route.clone();
            self.side_visible = true;
        } else {
            self.route = route.clone();
        }
    }

    fn request_quit(&mut self) {
        self.quit_requested = true;
    }

    fn open_automation_uri(&mut self, uri: &str) -> Result<Object, (String, String)> {
        self.opened_targets.push(format!("uri:{uri}"));
        let mut o = Object::new();
        o.insert("kind", "uri");
        Ok(o)
    }
    fn open_item_ref(&mut self, raw_ref: &str) -> Result<Object, (String, String)> {
        self.opened_targets.push(format!("ref:{raw_ref}"));
        let mut o = Object::new();
        o.insert("kind", "ref");
        Ok(o)
    }
    fn open_date(&mut self, d: Date) -> Result<Object, (String, String)> {
        self.opened_targets.push(format!("date:{d}"));
        let mut o = Object::new();
        o.insert("kind", "journal");
        o.insert("date", d.to_string());
        Ok(o)
    }
    fn open_period(&mut self, period: &str) -> Result<Object, (String, String)> {
        self.opened_targets.push(format!("period:{period}"));
        let mut o = Object::new();
        o.insert("kind", "period");
        o.insert("period", period);
        Ok(o)
    }
    fn open_page_or_link(&mut self, target: &str) -> Result<Object, (String, String)> {
        self.opened_targets.push(format!("page:{target}"));
        let mut o = Object::new();
        o.insert("kind", "page");
        o.insert("path", target);
        Ok(o)
    }
    fn commands(&self) -> Vec<Value> {
        Vec::new()
    }
    fn run_command(&mut self, id: &str) -> Result<Object, (String, String)> {
        let mut o = Object::new();
        o.insert("ran", id);
        Ok(o)
    }
    fn capture(&mut self, text: &str, as_task: bool) -> Result<Object, (String, String)> {
        let mut o = Object::new();
        o.insert("text", text);
        o.insert("task", as_task);
        Ok(o)
    }

    fn window(&self) -> Option<WindowSnapshot> {
        self.window.clone()
    }
    fn prepare_input(&mut self) {}
    fn ui_nodes(&self) -> Vec<UiNode> {
        self.nodes.clone()
    }
    fn scroll_into_view(&mut self, id: UiItemId) -> bool {
        self.nodes
            .iter()
            .find(|n| n.id == id)
            .is_some_and(|n| n.on_screen)
    }
    fn perform_gesture(&mut self, gesture: UiGesture) -> Result<(), (String, String)> {
        self.gestures.push(gesture);
        Ok(())
    }
    fn capture_screenshot(&mut self) -> Result<CapturedPng, (String, String)> {
        Ok(CapturedPng {
            png_bytes: self.screenshot_bytes.clone(),
            width: 1280,
            height: 800,
            device_pixel_ratio: 2.0,
        })
    }
    fn save_screenshot_file(
        &mut self,
        _png: &CapturedPng,
        requested_path: &str,
    ) -> Result<String, (String, String)> {
        Ok(if requested_path.is_empty() {
            "/run/user/1000/brulion-shot.png".to_owned()
        } else {
            requested_path.to_owned()
        })
    }

    fn eval_script(&mut self, code: &str) -> Result<Object, (String, String)> {
        let mut o = Object::new();
        o.insert("value", code);
        Ok(o)
    }
    fn extension_list(&self) -> Object {
        Object::new()
    }
    fn load_live(&mut self, who: &str, _params: &Object) -> Result<Object, (String, String)> {
        let mut o = Object::new();
        o.insert("who", who);
        Ok(o)
    }
    fn unload_live(&mut self, _params: &Object) -> Result<Object, (String, String)> {
        Ok(Object::new())
    }
    fn reload_extensions(&mut self) -> Vec<Value> {
        Vec::new()
    }
    fn console_lines(&self, _limit: usize) -> Object {
        Object::new()
    }
    fn settings_list(&self) -> Vec<Value> {
        Vec::new()
    }
    fn set_setting(
        &mut self,
        who: &str,
        key: &str,
        _value: &Value,
    ) -> Result<Object, (String, String)> {
        self.live_settings.push((who.to_owned(), key.to_owned()));
        let mut o = Object::new();
        o.insert("key", key);
        o.insert("who", who);
        Ok(o)
    }
    fn set_theme(&mut self, who: &str, _params: &Object) -> Result<Object, (String, String)> {
        let mut o = Object::new();
        o.insert("who", who);
        Ok(o)
    }
    fn contributions(&self, _slot: &str) -> Result<Object, (String, String)> {
        Ok(Object::new())
    }
    fn set_item_property(
        &mut self,
        who: &str,
        _id: UiItemId,
        property: &str,
        _value: &Value,
    ) -> Result<Object, (String, String)> {
        let mut o = Object::new();
        o.insert("who", who);
        o.insert("property", property);
        Ok(o)
    }
    fn live_changes(&self) -> (Vec<Value>, Vec<Value>, i32) {
        (Vec::new(), Vec::new(), 1)
    }
    fn revert_live(&mut self, _who: &str) -> (i32, Vec<Value>) {
        (1, Vec::new())
    }
    fn handle_chat(&mut self, request: &ControlRequest, reply: ControlReply) {
        self.chat_calls.push(request.method.clone());
        let mut o = Object::new();
        o.insert("method", request.method.clone());
        reply.ok(o);
    }
    fn run_hook(&mut self, token: &str, body: HookBody) -> HookOutcome {
        self.hooks.push((token.to_owned(), body));
        HookOutcome {
            status: "started".to_owned(),
            conversation: "Czaty/hook.md".to_owned(),
            retry_after_ms: 0,
        }
    }
}

fn call_sync(
    rc: &mut RemoteControl,
    host: &mut FakeRcHost,
    req: ControlRequest,
) -> ControlResponse {
    let (reply, slot) = ControlReply::capture();
    rc.handle(host, &req, reply);
    slot.borrow_mut().take().expect("synchronous response")
}

#[test]
fn grants_socket_activation_and_scope_enforcement() {
    let transport = Rc::new(RefCell::new(FakeControlTransport::new()));
    let clock = make_clock();
    let mut host = FakeRcHost::default();
    let mut rc = RemoteControl::new(
        RemoteControlOptions {
            key: "/run/user/1000/brulion-control".to_owned(),
            forced: false,
        },
        Rc::clone(&transport) as Rc<RefCell<dyn ControlTransport>>,
        Arc::clone(&clock) as Arc<dyn Clock>,
    );

    // Setting off & no grants -> not listening.
    rc.apply(&mut host);
    assert!(!rc.is_listening());
    assert!(!rc.is_active());

    // Grant starts the socket in grant-only mode (listening = true, active/open = false).
    let hook_tok = rc.hook_grant(&mut host);
    assert!(!hook_tok.is_empty());
    assert!(rc.is_listening());
    assert!(!rc.is_active());

    // Every grant scope allows hello; Hook scope allows ONLY hello and chatHook; Full forbids chatHook.
    assert!(method_allowed_for_scope("hello", GrantScope::Full));
    assert!(method_allowed_for_scope("hello", GrantScope::Chat));
    assert!(method_allowed_for_scope("hello", GrantScope::Hook));
    assert!(method_allowed_for_scope("hello", GrantScope::Share));
    assert!(method_allowed_for_scope("chatHook", GrantScope::Hook));
    assert!(!method_allowed_for_scope("state", GrantScope::Hook));
    assert!(!method_allowed_for_scope("chatHook", GrantScope::Full));
    assert!(method_allowed_for_scope("chatLive", GrantScope::Share));
    assert!(!method_allowed_for_scope("chatNotify", GrantScope::Share));
    assert!(method_allowed_for_scope("chatNotify", GrantScope::Chat));

    // Revoking last grant stops socket when setting is off.
    rc.revoke_grant(&mut host, &hook_tok);
    assert!(!rc.is_listening());

    // Enabling setting opens socket for everyone of this user.
    host.setting = true;
    rc.apply(&mut host);
    assert!(rc.is_listening());
    assert!(rc.is_active());
    assert!(host.info.active);
}

#[test]
fn hello_state_navigate_and_five_step_open() {
    let transport = Rc::new(RefCell::new(FakeControlTransport::new()));
    let clock = make_clock();
    let mut host = FakeRcHost {
        setting: true,
        ..Default::default()
    };
    let mut rc = RemoteControl::new(
        RemoteControlOptions {
            key: "/run/brulion".to_owned(),
            forced: true,
        },
        Rc::clone(&transport) as Rc<RefCell<dyn ControlTransport>>,
        Arc::clone(&clock) as Arc<dyn Clock>,
    );
    rc.apply(&mut host);

    let hello = call_sync(
        &mut rc,
        &mut host,
        ControlRequest {
            method: "hello".to_owned(),
            client: "agent-test".to_owned(),
            ..ControlRequest::default()
        },
    );
    let res = hello.result().expect("hello ok");
    assert_eq!(res.value("protocol").to_int(), CONTROL_PROTOCOL_VERSION);
    assert_eq!(res.value("client").to_qstring(), "agent-test");

    // Navigate with string shorthand + invalid view error.
    let mut nav_p = Object::new();
    nav_p.insert("route", "settings");
    let nav = call_sync(
        &mut rc,
        &mut host,
        ControlRequest {
            method: "navigate".to_owned(),
            params: nav_p,
            ..ControlRequest::default()
        },
    );
    assert!(nav.is_ok());
    assert_eq!(host.route.value("view").to_qstring(), "settings");

    let mut bad_p = Object::new();
    bad_p.insert("route", "nieistniejacy_widok");
    let bad = call_sync(
        &mut rc,
        &mut host,
        ControlRequest {
            method: "navigate".to_owned(),
            params: bad_p,
            ..ControlRequest::default()
        },
    );
    assert_eq!(bad.error().expect("err").code, error_code::BAD_PARAMS);

    // 5-step open resolution: URI, item ref, ISO date, Polish natural date, period, page.
    for target in [
        "brulion://open?page=Dom",
        "Notatki/Dom.md#L5@1234abcd",
        "2026-11-22",
        "jutro",
        "2026-W47",
        "Projekty/Łódź.md",
    ] {
        let mut p = Object::new();
        p.insert("target", target);
        let r = call_sync(
            &mut rc,
            &mut host,
            ControlRequest {
                method: "open".to_owned(),
                params: p,
                ..ControlRequest::default()
            },
        );
        assert!(r.is_ok(), "open failed for {target}");
    }
    assert_eq!(host.opened_targets[0], "uri:brulion://open?page=Dom");
    assert_eq!(host.opened_targets[1], "ref:Notatki/Dom.md#L5@1234abcd");
    assert_eq!(host.opened_targets[2], "date:2026-11-22");
    assert_eq!(host.opened_targets[3], "date:2026-11-23");
    assert_eq!(host.opened_targets[4], "period:2026-W47");
    assert_eq!(host.opened_targets[5], "page:Projekty/Łódź.md");
}

#[test]
fn secret_fields_are_redacted_and_handles_track_staleness_and_offscreen() {
    let transport = Rc::new(RefCell::new(FakeControlTransport::new()));
    let clock = make_clock();
    let mut host = FakeRcHost {
        nodes: vec![
            UiNode {
                id: UiItemId(1),
                item_type: "TextField".to_owned(),
                object_name: "passwordField".to_owned(),
                text: "TajneHasło123!".to_owned(),
                secret: true,
                rect: UiRect {
                    x: 10.0,
                    y: 10.0,
                    width: 200.0,
                    height: 32.0,
                },
                ..UiNode::default()
            },
            UiNode {
                id: UiItemId(2),
                item_type: "Button".to_owned(),
                object_name: "saveBtn".to_owned(),
                text: "Zapisz notatkę".to_owned(),
                rect: UiRect {
                    x: 50.0,
                    y: 100.0,
                    width: 120.0,
                    height: 40.0,
                },
                ..UiNode::default()
            },
            UiNode {
                id: UiItemId(3),
                item_type: "Button".to_owned(),
                object_name: "farBtn".to_owned(),
                text: "Daleko".to_owned(),
                on_screen: false,
                rect: UiRect {
                    x: 50.0,
                    y: 3000.0,
                    width: 120.0,
                    height: 40.0,
                },
                ..UiNode::default()
            },
        ],
        ..Default::default()
    };
    let mut rc = RemoteControl::new(
        RemoteControlOptions {
            key: "/run/brulion".to_owned(),
            forced: true,
        },
        Rc::clone(&transport) as Rc<RefCell<dyn ControlTransport>>,
        Arc::clone(&clock) as Arc<dyn Clock>,
    );
    rc.apply(&mut host);

    // Find by secret text MUST NOT match password field!
    let mut find_secret = Object::new();
    find_secret.insert("text", "TajneHasło");
    let res = call_sync(
        &mut rc,
        &mut host,
        ControlRequest {
            method: "find".to_owned(),
            params: find_secret,
            ..ControlRequest::default()
        },
    );
    assert_eq!(res.result().expect("ok").value("count").to_int(), 0);

    // Find by objectName returns the field WITHOUT its secret text.
    let mut find_pw = Object::new();
    find_pw.insert("objectName", "passwordField");
    let res = call_sync(
        &mut rc,
        &mut host,
        ControlRequest {
            method: "find".to_owned(),
            params: find_pw,
            ..ControlRequest::default()
        },
    );
    let pw_item = res
        .result()
        .expect("ok")
        .value("items")
        .at(0)
        .as_object()
        .expect("item");
    assert!(pw_item.value("text").is_undefined());
    assert!(pw_item.value("secret").to_bool());

    // Find saveBtn -> stable handle -> click hits its center.
    let mut find_btn = Object::new();
    find_btn.insert("objectName", "saveBtn");
    let res = call_sync(
        &mut rc,
        &mut host,
        ControlRequest {
            method: "find".to_owned(),
            params: find_btn,
            ..ControlRequest::default()
        },
    );
    let btn_handle = res
        .result()
        .expect("ok")
        .value("items")
        .at(0)
        .get("handle")
        .to_qstring();

    let mut click_p = Object::new();
    click_p.insert("handle", btn_handle.clone());
    let click_res = call_sync(
        &mut rc,
        &mut host,
        ControlRequest {
            method: "click".to_owned(),
            params: click_p.clone(),
            ..ControlRequest::default()
        },
    );
    assert!(click_res.is_ok());
    assert_eq!(
        click_res.result().expect("ok").value("x").to_double(),
        110.0
    );
    assert_eq!(
        click_res.result().expect("ok").value("y").to_double(),
        120.0
    );
    assert_eq!(host.gestures.len(), 1);

    // Off-screen item fails with off_screen.
    let mut far_p = Object::new();
    far_p.insert("objectName", "farBtn");
    let far_res = call_sync(
        &mut rc,
        &mut host,
        ControlRequest {
            method: "click".to_owned(),
            params: far_p,
            ..ControlRequest::default()
        },
    );
    assert_eq!(far_res.error().expect("err").code, error_code::OFF_SCREEN);

    // Removing saveBtn makes its handle stale_handle (distinct from unknown handle not_found).
    host.nodes.retain(|n| n.id != UiItemId(2));
    let stale_res = call_sync(
        &mut rc,
        &mut host,
        ControlRequest {
            method: "click".to_owned(),
            params: click_p,
            ..ControlRequest::default()
        },
    );
    assert_eq!(
        stale_res.error().expect("err").code,
        error_code::STALE_HANDLE
    );

    let mut bogus_p = Object::new();
    bogus_p.insert("handle", "h999");
    let bogus_res = call_sync(
        &mut rc,
        &mut host,
        ControlRequest {
            method: "click".to_owned(),
            params: bogus_p,
            ..ControlRequest::default()
        },
    );
    assert_eq!(bogus_res.error().expect("err").code, error_code::NOT_FOUND);
}

#[test]
fn in_process_dispatch_screenshot_inline_blocks_quit_and_chat_hook_truncates() {
    let transport = Rc::new(RefCell::new(FakeControlTransport::new()));
    let clock = make_clock();
    let mut host = FakeRcHost::default();
    let mut rc = RemoteControl::new(
        RemoteControlOptions {
            key: String::new(), // Android/WASM: no socket
            forced: false,
        },
        Rc::clone(&transport) as Rc<RefCell<dyn ControlTransport>>,
        Arc::clone(&clock) as Arc<dyn Clock>,
    );

    let tok = rc.local_grant("Claude Code on pi", false);
    assert!(!rc.is_listening());

    // quit is refused in-process.
    let (reply, slot) = ControlReply::capture();
    rc.dispatch(&mut host, &tok, "quit", Object::new(), reply);
    assert_eq!(
        slot.borrow()
            .as_ref()
            .expect("resp")
            .error()
            .expect("err")
            .code,
        error_code::REFUSED
    );
    assert!(!host.quit_requested);

    // Chat request routes to handle_chat.
    let (reply, slot) = ControlReply::capture();
    rc.dispatch(&mut host, &tok, "chats", Object::new(), reply);
    assert!(slot.borrow().as_ref().expect("resp").is_ok());
    assert_eq!(host.chat_calls, vec!["chats"]);

    // screenshot returns inline base64 PNG (not a path).
    let (reply, slot) = ControlReply::capture();
    rc.dispatch(&mut host, &tok, "screenshot", Object::new(), reply);
    let shot = slot.borrow();
    let res = shot.as_ref().expect("resp").result().expect("ok");
    assert!(!res.value("png").to_qstring().is_empty());
    assert!(res.value("path").is_undefined());

    // Live setting attribution carries "live:<client>".
    let mut set_p = Object::new();
    set_p.insert("key", "ui/accent");
    set_p.insert("value", "teal");
    let (reply, slot) = ControlReply::capture();
    rc.dispatch(&mut host, &tok, "set", set_p, reply);
    assert!(slot.borrow().as_ref().expect("resp").is_ok());
    assert_eq!(
        host.live_settings,
        vec![("live:Claude Code on pi".to_owned(), "ui/accent".to_owned())]
    );

    // chatHook with oversized text is truncated to MAX_TEXT_BYTES and marked cut=true.
    let mut hook_p = Object::new();
    hook_p.insert("token", "abc");
    hook_p.insert("kind", "text");
    hook_p.insert("text", "ż".repeat(MAX_TEXT_BYTES));
    let hook_res = call_sync(
        &mut rc,
        &mut host,
        ControlRequest {
            method: "chatHook".to_owned(),
            params: hook_p,
            granted: true,
            scope: Some(GrantScope::Hook),
            ..ControlRequest::default()
        },
    );
    assert_eq!(
        hook_res.result().expect("ok").value("status").to_qstring(),
        "started"
    );
    assert!(host.hooks[0].1.cut);
    assert!(host.hooks[0].1.text.len() <= MAX_TEXT_BYTES);
}

#[test]
fn wait_for_and_events_long_poll_and_ring_buffer_cap() {
    let transport = Rc::new(RefCell::new(FakeControlTransport::new()));
    let clock = make_clock();
    let mut host = FakeRcHost::default();
    let mut rc = RemoteControl::new(
        RemoteControlOptions {
            key: "/run/brulion".to_owned(),
            forced: true,
        },
        Rc::clone(&transport) as Rc<RefCell<dyn ControlTransport>>,
        Arc::clone(&clock) as Arc<dyn Clock>,
    );
    rc.apply(&mut host);

    // waitFor view=tasks waits until route changes, then resolves.
    let mut wait_p = Object::new();
    wait_p.insert("view", "tasks");
    wait_p.insert("timeoutMs", 1000);
    let (reply, slot) = ControlReply::capture();
    rc.handle(
        &mut host,
        &ControlRequest {
            method: "waitFor".to_owned(),
            params: wait_p,
            ..ControlRequest::default()
        },
        reply,
    );
    assert!(slot.borrow().is_none());

    host.route = view_route("tasks");
    clock.advance(50);
    rc.on_tick(&mut host);
    let done = slot.borrow();
    assert_eq!(
        done.as_ref()
            .expect("done")
            .result()
            .expect("ok")
            .value("waitedMs")
            .to_int(),
        50
    );

    // Long-poll events wakes when a toast arrives.
    let mut ev_p = Object::new();
    ev_p.insert("since", 0);
    ev_p.insert("waitMs", 500);
    let (ev_reply, ev_slot) = ControlReply::capture();
    rc.handle(
        &mut host,
        &ControlRequest {
            method: "events".to_owned(),
            params: ev_p,
            ..ControlRequest::default()
        },
        ev_reply,
    );
    assert!(ev_slot.borrow().is_none());
    rc.on_toast_shown("Zapisano stronę", "success");
    assert!(ev_slot.borrow().as_ref().expect("woken").is_ok());

    // Event ring buffer caps at MAX_EVENTS.
    for i in 0..(MAX_EVENTS + 40) {
        let mut d = Object::new();
        d.insert("n", i as i64);
        rc.note_event("notes", d);
    }
    let all = call_sync(
        &mut rc,
        &mut host,
        ControlRequest {
            method: "events".to_owned(),
            ..ControlRequest::default()
        },
    );
    assert_eq!(
        all.result()
            .expect("ok")
            .value("events")
            .as_array()
            .expect("arr")
            .len(),
        MAX_EVENTS
    );
}

proptest! {
    #[test]
    fn prop_request_response_wire_roundtrip(
        id in 1i64..100_000,
        method in "[a-zA-Z]{1,20}",
        val in "[a-ząćęłńóśźżA-Z0-9 _-]{0,40}",
    ) {
        let line = format!(r#"{{"id":{id},"method":"{method}","params":{{"x":"{val}"}}}}"#);
        let req = parse_request_line(line.as_bytes()).expect("valid request");
        prop_assert_eq!(req.id.to_integer(), id);
        prop_assert_eq!(req.method, method);
        prop_assert_eq!(req.params.value("x").to_qstring(), val.as_str());

        let mut res = Object::new();
        res.insert("okVal", val);
        let encoded = encode_response_line(&req.id, &ControlResponse::ok(res));
        let parsed = parse(&encoded).expect("valid response json");
        prop_assert!(parsed.get("ok").to_bool());
        prop_assert_eq!(parsed.get("id").to_integer(), id);
    }
}

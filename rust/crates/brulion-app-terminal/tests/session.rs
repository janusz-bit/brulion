//! Port of `TerminalSession` tests from `tests/app/terminal/tst_terminal.cpp` (local POSIX,
//! Windows ConPTY logic, and remote terminal sessions over in-memory host doubles).

use std::rc::Rc;

use brulion_app_terminal::testing::FakeTerminalHost;
use brulion_app_terminal::{
    RemotePlace, SessionEvent, TerminalPlatform, TerminalRegistry, TerminalSession, TerminalView,
};
use brulion_host::HttpResponse;
use brulion_host::testing::FakeHttp;
use brulion_qt::base64;
use brulion_qurl::Url;

fn screen_text(session: &TerminalSession) -> String {
    session.terminal().screen().text()
}

#[test]
fn availability() {
    let host = FakeTerminalHost::shared();
    host.set_pty_available(false);
    let registry = TerminalRegistry::new(host.clone());
    assert!(!registry.available());

    let mut session = TerminalSession::new(host.clone());
    assert!(!session.available());
    assert!(!session.start());
    assert!(!session.error_string().is_empty());
    assert!(!session.is_running());

    host.set_pty_available(true);
    assert!(session.available());
    assert!(session.start());
    assert!(session.is_running());
    assert!(session.error_string().is_empty());
}

#[test]
fn echo_through_cat() {
    let host = FakeTerminalHost::shared();
    let mut session = TerminalSession::new(host.clone());
    session.set_command("cat");
    session.take_events();

    assert!(session.start());
    let pty = host.last_pty().expect("pty created");
    assert!(session.is_running());
    assert!(!session.has_exited());
    assert_eq!(session.exit_code(), -1);
    assert_eq!(session.title(), "cat");
    assert_eq!(session.command_line(), &["/bin/sh", "-lc", "cat"]);

    session.write("zażółć\r");
    assert_eq!(pty.all_written(), "zażółć\r".as_bytes());
    pty.push_output("zażółć\r\nzażółć\r\n".as_bytes());
    session.poll();
    assert_eq!(screen_text(&session).matches("zażółć").count(), 2);

    session.paste("gęślą\njaźń\n");
    let written = String::from_utf8(pty.all_written()).expect("utf8");
    assert!(written.contains("gęślą\rjaźń\r"));
    pty.push_output("gęślą\r\ngęślą\r\njaźń\r\njaźń\r\n".as_bytes());
    session.poll();
    assert_eq!(screen_text(&session).matches("gęślą").count(), 2);
    assert_eq!(screen_text(&session).matches("jaźń").count(), 2);

    session.write("\x04");
    pty.push_exit(0, false);
    session.poll();

    let events = session.take_events();
    assert!(events.contains(&SessionEvent::Exited(0)));
    assert_eq!(
        events
            .iter()
            .filter(|e| **e == SessionEvent::RunningChanged)
            .count(),
        2
    );
    assert_eq!(session.exit_code(), 0);
    assert!(session.has_exited());
    assert!(!session.is_running());

    // Input after exit goes nowhere.
    let before = pty.all_written().len();
    session.write("lost");
    assert_eq!(pty.all_written().len(), before);
}

#[test]
fn shell_in_folder() {
    let host = FakeTerminalHost::shared();
    let folder = "/tmp/projekt żółw";
    host.add_dir(folder);
    let mut session = TerminalSession::new(host.clone());
    session.set_folder(folder);
    assert!(session.start());
    let pty = host.last_pty().expect("pty");
    assert_eq!(session.title(), "sh");
    assert_eq!(pty.state().started[0].working_dir, folder);

    session.write("pwd\r");
    pty.push_output(format!("{folder}\r\n").as_bytes());
    session.poll();
    assert!(screen_text(&session).contains(&format!("{folder}\n")));

    session.write("exit 5\r");
    pty.push_exit(5, false);
    session.poll();
    assert_eq!(session.exit_code(), 5);
}

#[test]
fn size_of_the_pty() {
    let host = FakeTerminalHost::shared();
    let mut session = TerminalSession::new(host.clone());
    session.resize(100, 30);
    let events = session.take_events();
    assert_eq!(
        events
            .iter()
            .filter(|e| **e == SessionEvent::SizeChanged)
            .count(),
        1
    );
    assert_eq!(session.columns(), 100);
    assert_eq!(session.rows(), 30);

    session.resize(0, 0); // ignored
    assert_eq!(session.columns(), 100);
    assert_eq!(session.rows(), 30);

    session.set_command("stty size; read x; stty size");
    assert!(session.start());
    let pty = host.last_pty().expect("pty");
    assert_eq!(pty.state().started[0].columns, 100);
    assert_eq!(pty.state().started[0].rows, 30);

    session.resize(120, 40);
    assert_eq!(pty.state().resizes.last(), Some(&(120, 40)));
}

#[test]
fn title_from_program() {
    let host = FakeTerminalHost::shared();
    let mut session = TerminalSession::new(host.clone());
    session.set_command("printf '\\033]0;Mój tytuł\\007'");
    session.set_label("Skrypt");
    assert_eq!(session.title(), "Skrypt");
    session.take_events();

    assert!(session.start());
    let pty = host.last_pty().expect("pty");
    pty.push_output("\x1b]0;Mój tytuł\x07".as_bytes());
    pty.push_exit(0, false);
    session.poll();
    assert_eq!(session.title(), "Mój tytuł");
    assert!(session.take_events().contains(&SessionEvent::TitleChanged));

    // OSC 7 working directory with percent-encoded Polish letters.
    let mut cwd = TerminalSession::new(host.clone());
    assert!(cwd.start());
    let cwd_pty = host.last_pty().expect("pty");
    cwd_pty.push_output(b"\x1b]7;file://host/tmp/kat%C3%B3w\x07");
    cwd_pty.push_exit(0, false);
    cwd.poll();
    assert_eq!(cwd.working_directory(), "/tmp/katów");
}

#[test]
fn stop_and_restart() {
    let host = FakeTerminalHost::shared();
    let mut session = TerminalSession::new(host.clone());
    session.set_command("echo started; sleep 100");
    assert!(session.start());
    assert!(session.start()); // running already: idempotent
    let pty = host.last_pty().expect("pty");
    assert_eq!(pty.state().started.len(), 1);

    pty.push_output(b"started\r\n");
    session.poll();
    assert!(screen_text(&session).contains("started"));

    session.stop();
    session.poll();
    assert_eq!(session.exit_code(), 128 + 1); // SIGHUP
    assert!(session.has_exited());
    assert!(!session.is_running());

    // Restart: clean screen, same command again.
    assert!(session.start());
    assert!(session.is_running());
    assert!(!session.has_exited());
    pty.push_output(b"started\r\n");
    session.poll();
    assert_eq!(screen_text(&session).matches("started").count(), 1);
}

#[test]
fn exit_codes() {
    let host = FakeTerminalHost::shared();
    let mut failing = TerminalSession::new(host.clone());
    failing.set_command("exit 3");
    assert!(failing.start());
    assert!(failing.error_string().is_empty());
    host.last_pty().expect("pty").push_exit(3, false);
    failing.poll();
    assert_eq!(failing.exit_code(), 3);

    let mut missing = TerminalSession::new(host.clone());
    missing.set_command("brulion-no-such-command-xyz");
    assert!(missing.start());
    host.last_pty().expect("pty").push_exit(127, false);
    missing.poll();
    assert_eq!(missing.exit_code(), 127);

    // Nonexistent folder falls back to home in current_directory().
    let mut home = TerminalSession::new(host.clone());
    home.set_folder("/nonexistent/folder");
    assert_eq!(home.current_directory(), "/home/user");
}

#[test]
fn busy_with_a_job() {
    let host = FakeTerminalHost::shared();
    let mut shell = TerminalSession::new(host.clone());
    assert!(shell.start());
    let pty = host.last_pty().expect("pty");
    assert!(!shell.is_busy());

    // Foreground job starts after user input.
    shell.write("sleep 100\r");
    pty.set_foreground_job(true);
    assert!(shell.busy_soon_active());
    host.advance_ms(120);
    shell.run_timers();
    assert!(shell.is_busy());
    assert!(shell.busy_poll_active());

    // ^C ends the foreground job; poll timer notices it.
    shell.write("\x03");
    pty.set_foreground_job(false);
    host.advance_ms(2000);
    shell.run_timers();
    assert!(!shell.is_busy());
    assert!(shell.is_running());

    // A session's own command is always busy while running, idle after exit.
    let mut cmd = TerminalSession::new(host.clone());
    cmd.set_command("sleep 0.3");
    assert!(cmd.start());
    assert!(cmd.is_busy());
    host.last_pty().expect("pty").push_exit(0, false);
    cmd.poll();
    assert!(cmd.has_exited());
    assert!(!cmd.is_busy());
}

#[test]
fn marks_while_not_shown() {
    let host = FakeTerminalHost::shared();
    let session = TerminalSession::new_shared(host.clone());
    session.borrow_mut().set_command("cat");
    assert!(session.borrow_mut().start());
    let pty = host.last_pty().expect("pty");

    // Output within the first 500 ms (quiet start) sets no activity mark.
    pty.push_output(b"start\r\n");
    session.borrow_mut().poll();
    assert!(!session.borrow().has_activity());

    // After 500 ms, output while unshown sets activity; bell sets bell_rung.
    host.advance_ms(600);
    pty.push_output("zażółć\r\n".as_bytes());
    session.borrow_mut().poll();
    assert!(session.borrow().has_activity());
    assert!(!session.borrow().bell_rung());

    pty.push_output(b"\x07");
    session.borrow_mut().poll();
    assert!(session.borrow().bell_rung());

    // Showing clears both marks; output while shown leaves none.
    session.borrow_mut().set_shown(true);
    assert!(session.borrow().is_shown());
    assert!(!session.borrow().has_activity());
    assert!(!session.borrow().bell_rung());
    pty.push_output("gęślą\r\n".as_bytes());
    session.borrow_mut().poll();
    assert!(!session.borrow().has_activity());
    session.borrow_mut().set_shown(false);
    assert!(!session.borrow().is_shown());

    // View visibility drives session.is_shown().
    let mut view = TerminalView::new(host.clone());
    view.set_in_window(true);
    view.set_visible(true);
    view.set_session(Some(&session));
    assert!(session.borrow().is_shown());
    view.set_visible(false);
    assert!(!session.borrow().is_shown());
    view.set_visible(true);
    assert!(session.borrow().is_shown());
    view.set_session(None);
    assert!(!session.borrow().is_shown());
}

#[test]
fn current_directory() {
    let host = FakeTerminalHost::shared();
    host.add_dir("/tmp/work");
    host.add_dir("/tmp/work/podkatalog");

    let mut session = TerminalSession::new(host.clone());
    assert_eq!(session.current_directory(), "/home/user");
    session.set_folder("/tmp/work/brak");
    assert_eq!(session.current_directory(), "/home/user");
    session.set_folder("/tmp/work");
    assert_eq!(session.current_directory(), "/tmp/work");

    assert!(session.start());
    let pty = host.last_pty().expect("pty");
    pty.set_current_directory(Some("/tmp/work/podkatalog"));
    assert_eq!(session.current_directory(), "/tmp/work/podkatalog");
}

#[test]
fn appimage_env_stripped_on_start() {
    let host = FakeTerminalHost::shared();
    host.set_default_environment(vec![
        "PATH=/usr/bin".to_owned(),
        "APPIMAGE=/tmp/x.AppImage".to_owned(),
        "APPDIR=/tmp/mount".to_owned(),
        "ARGV0=brulion".to_owned(),
        "OWD=/home/user".to_owned(),
        "LANG=pl_PL.UTF-8".to_owned(),
    ]);
    let mut session = TerminalSession::new(host.clone());
    assert!(session.start());
    let pty = host.last_pty().expect("pty");
    let state = pty.state();
    let env = &state.started[0].environment;
    assert_eq!(env, &["PATH=/usr/bin", "LANG=pl_PL.UTF-8"]);
}

#[test]
fn windows_shell_in_folder() {
    let host = FakeTerminalHost::shared();
    host.set_platform(TerminalPlatform::Windows);
    host.set_user_shell(r"C:\Program Files\PowerShell\7\pwsh.exe");
    let folder = r"C:\Temp\projekt żółw";
    host.add_dir(folder);

    let mut session = TerminalSession::new(host.clone());
    session.set_folder(folder);
    assert!(session.start());
    assert_eq!(session.title(), "pwsh");
    assert_eq!(
        session.command_line(),
        &[r"C:\Program Files\PowerShell\7\pwsh.exe", "-NoLogo"]
    );
    host.last_pty().expect("pty").push_exit(5, false);
    session.poll();
    assert_eq!(session.exit_code(), 5);
}

#[test]
fn windows_commands() {
    let host = FakeTerminalHost::shared();
    host.set_platform(TerminalPlatform::Windows);
    host.set_user_shell(r"C:\Program Files\PowerShell\7\pwsh.exe");

    // PowerShell: -EncodedCommand, label takes precedence over console title.
    let mut ps = TerminalSession::new(host.clone());
    ps.set_command("echo 'zażółć gęślą'; exit 3");
    ps.set_label("Skrypt");
    assert!(ps.start());
    assert_eq!(ps.command_line()[2], "-EncodedCommand");
    let ps_pty = host.last_pty().expect("pty");
    ps_pty.push_output(b"\x1b]0;C:\\Windows\\pwsh.exe\x07za\xc5\xbc\xc3\xb3\xc5\x82\xc4\x87\r\n");
    ps_pty.push_exit(3, false);
    ps.poll();
    assert_eq!(ps.exit_code(), 3);
    assert_eq!(ps.title(), "Skrypt");

    // cmd.exe: native arguments `/d /s /c "..."`.
    host.set_user_shell(r"C:\Windows\System32\cmd.exe");
    let mut cmd = TerminalSession::new(host.clone());
    cmd.set_command("echo zażółć gęślą& exit 5");
    assert!(cmd.start());
    assert_eq!(
        cmd.command_line().last().map(String::as_str),
        Some("/d /s /c \"echo zażółć gęślą& exit 5\"")
    );
    host.last_pty().expect("pty").push_exit(5, false);
    cmd.poll();
    assert_eq!(cmd.exit_code(), 5);
}

#[test]
fn windows_stop_and_restart() {
    let host = FakeTerminalHost::shared();
    host.set_platform(TerminalPlatform::Windows);
    host.set_user_shell(r"C:\Program Files\PowerShell\7\pwsh.exe");

    let mut session = TerminalSession::new(host.clone());
    session.set_command("echo started; Start-Sleep 100");
    assert!(session.start());
    let pty = host.last_pty().expect("pty");
    pty.push_output(b"started\r\n");
    session.poll();
    assert!(screen_text(&session).contains("started"));

    // Windows NTSTATUS negative exit code preserved as-is even when crashed=true.
    pty.push_exit(-1073741510, true);
    session.poll();
    assert_eq!(session.exit_code(), -1073741510);
    assert!(session.has_exited());

    // Restart clears screen.
    assert!(session.start());
    pty.push_output(b"started\r\n");
    session.poll();
    assert_eq!(screen_text(&session).matches("started").count(), 1);
}

#[test]
fn remote_session_lifecycle_and_errors() {
    let host = FakeTerminalHost::shared();
    let http = Rc::new(FakeHttp::new(|req| {
        if req.method == "POST" && req.url.ends_with("/projects/proj/terminals") {
            return Ok(HttpResponse {
                status: 200,
                headers: Vec::new(),
                body: br#"{"terminal":"t_1"}"#.to_vec(),
            });
        }
        if req.method == "GET" && req.url.contains("/terminals/t_1/output") {
            let b64 = base64::encode("zażółć\r\n".as_bytes());
            let body =
                format!(r#"{{"from":0,"data":"{b64}","next":8,"exited":true,"exitCode":7}}"#);
            return Ok(HttpResponse {
                status: 200,
                headers: Vec::new(),
                body: body.into_bytes(),
            });
        }
        Ok(HttpResponse {
            status: 204,
            headers: Vec::new(),
            body: Vec::new(),
        })
    }));

    let mut session = TerminalSession::new(host.clone());
    session.set_remote(RemotePlace {
        http: http.clone(),
        base: Url::new("https://malinka.example.ts.net:8790"),
        token: "bat_secret".to_owned(),
        project: "proj".to_owned(),
        worktree: "/home/pi/repo".to_owned(),
        host: "malinka".to_owned(),
        thread: String::new(),
    });
    assert!(session.start());
    assert!(session.is_running());
    http.run_pending();
    session.poll();
    assert!(screen_text(&session).contains("zażółć"));
    assert!(session.has_exited());
    assert_eq!(session.exit_code(), 7);

    // An older host answering 404 not_found reports the update message.
    let old_http = Rc::new(FakeHttp::new(|_| {
        Ok(HttpResponse {
            status: 404,
            headers: Vec::new(),
            body: br#"{"error":{"code":"not_found","message":"missing"}}"#.to_vec(),
        })
    }));
    let mut old_session = TerminalSession::new(host);
    old_session.set_remote(RemotePlace {
        http: old_http.clone(),
        base: Url::new("https://malinka.example.ts.net:8790"),
        token: "bat_secret".to_owned(),
        project: "proj".to_owned(),
        worktree: String::new(),
        host: "malinka".to_owned(),
        thread: String::new(),
    });
    assert!(old_session.start());
    old_http.run_pending();
    old_session.poll();
    assert!(old_session.has_exited());
    assert_eq!(old_session.exit_code(), -1);
    assert_eq!(
        old_session.error_string(),
        "malinka runs no terminals for this device: update Brulion there."
    );
}

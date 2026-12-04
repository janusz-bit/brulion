//! The controller against the C++ one: command scripts (`common::script`) replayed here, their
//! states compared with the C++ controller's (`tests/oracle/controller.cpp`).

mod common;

use common::script;

/// Replays `CONTROLLER_SCRIPT` (a file of commands) and writes one state line per command to
/// `CONTROLLER_OUT` — the C++ oracle's output format, for a diff.
#[test]
#[ignore = "a tool: run with CONTROLLER_SCRIPT and CONTROLLER_OUT"]
fn replay_script() {
    let (Ok(input), Ok(output)) = (
        std::env::var("CONTROLLER_SCRIPT"),
        std::env::var("CONTROLLER_OUT"),
    ) else {
        return;
    };
    let mut f = None;
    let mut out = String::new();
    for line in std::fs::read_to_string(input).unwrap().lines() {
        script::replay(&mut f, line);
        out += &script::state(f.as_ref().unwrap());
        out.push('\n');
    }
    std::fs::write(output, out).unwrap();
}

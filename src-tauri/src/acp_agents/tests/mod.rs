//! Unit tests for `acp_agents` organized by domain submodule.

mod discovery_protocol;
mod secret_drop;
mod session;
mod share;
mod stderr;
mod tailscale_usage;

use std::fs;
use std::path::Path;

#[test]
fn acp_agents_module_is_split_into_focused_submodules() {
    const MAX_PRODUCTION_SUBMODULE_LINES: usize = 1_500;
    let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let monolith = src_dir.join("acp_agents.rs");
    let mod_dir = src_dir.join("acp_agents");
    let mod_rs = mod_dir.join("mod.rs");

    assert!(
        !monolith.exists(),
        "monolithic {} must be replaced by a module directory",
        monolith.display()
    );
    assert!(
        mod_rs.is_file(),
        "expected directory module entry point at {}",
        mod_rs.display()
    );
    let mod_src = fs::read_to_string(&mod_rs).expect("read acp_agents/mod.rs");
    assert!(
        mod_src.contains("#![forbid(unsafe_code)]"),
        "acp_agents/mod.rs must preserve #![forbid(unsafe_code)]"
    );

    let mut production_files = Vec::new();
    for entry in fs::read_dir(&mod_dir).expect("read src/acp_agents directory") {
        let path = entry.expect("dir entry").path();
        if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("rs") {
            let text = fs::read_to_string(&path).expect("read submodule");
            let line_count = text.lines().count();
            assert!(
                line_count <= MAX_PRODUCTION_SUBMODULE_LINES,
                "production submodule {} has {} lines (limit {})",
                path.display(),
                line_count,
                MAX_PRODUCTION_SUBMODULE_LINES
            );
            production_files.push(path);
        }
    }
    assert!(
        production_files.len() >= 8,
        "expected cohesive domain submodules under {}, found {}",
        mod_dir.display(),
        production_files.len()
    );
}

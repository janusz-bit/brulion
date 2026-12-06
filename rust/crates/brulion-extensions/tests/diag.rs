//! Temporary diagnostics of the escapes and hostile failures (removed once they are understood).

mod common;

use brulion_extensions::Limits;
use common::{ext, fixture, load_ok};

#[test]
fn diag_g() {
    let f = fixture();
    load_ok(
        &f.engine,
        &ext(
            "d",
            r#"
            brulion.command("x", function()
              local env = getfenv(1)
              zzz = 5
              local g = _G
              return {
                zzz_env = tostring(rawget(env, "zzz")),
                zzz_G = tostring(rawget(g, "zzz")),
                eq = tostring(g == env),
                raw_g = tostring(rawget(env, "_G") == env),
                nested = tostring((function() return _G == env end)()),
                nested_get = tostring((function() return rawget(env, "_G") == env end)()),
                pcall_src = tostring(debug.info(pcall, "s")),
                xpcall_src = tostring(debug.info(xpcall, "s")),
                find_src = tostring(debug.info(string.find, "s")),
                g_pcall_src = tostring(rawget(g, "pcall") and debug.info(rawget(g, "pcall"), "s")),
                env_pcall = tostring(rawget(env, "pcall")),
                same_pcall = tostring(pcall == rawget(g, "pcall")),
                resume_src = tostring(debug.info(coroutine.resume, "s")),
              }
            end)
        "#,
            true,
        ),
    );
    let r = f.engine.run_command("d", "x", &Default::default());
    panic!("DIAG_G {:?} {:?} {}", r.status, r.value, r.error);
}

#[test]
fn diag_memory() {
    let f = fixture();
    load_ok(
        &f.engine,
        &ext(
            "m",
            r#"
            brulion.command("x", function()
              local ok, e = pcall(function() local s = 'x' while true do s = s .. s end end)
              return { ok = tostring(ok), e = tostring(e), eq = tostring(e == "not enough memory"),
                       src = tostring(debug.info(pcall, "s")) }
            end)
        "#,
            true,
        ),
    );
    f.engine.set_limits(Limits {
        timeout_ms: 3000,
        memory_bytes: f.engine.memory_used() + (16 << 20),
    });
    let r = f.engine.run_command("m", "x", &Default::default());
    panic!("DIAG_MEMORY {:?} {:?} {}", r.status, r.value, r.error);
}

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
              return {
                eq = tostring(_G == env), rawG = tostring(rawget(env, "_G") == env),
                tG = type(_G), mt = tostring(getmetatable(_G)), envmt = tostring(getmetatable(env)),
                g2 = tostring(env._G == env), fe = tostring(getfenv(0) == env),
                hasbrulion = tostring(rawget(_G, "brulion") ~= nil),
                hasgetfenv = tostring(rawget(_G, "getfenv") ~= nil),
                gname = tostring(_G), ename = tostring(env),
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
              return { ok = tostring(ok), t = type(e), e = tostring(e), eq = tostring(e == "not enough memory"),
                       pc = tostring(pcall) }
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

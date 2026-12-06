//! The VM and an extension's environment (`Engine::start`, `pushEnvironment`): the sandbox, the
//! trusted preludes, each extension's own globals and its read-only `brulion` table.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use mlua::{Function, Lua, LuaOptions, MultiValue, StdLib, Table, Value};

use super::{Limits, Shared, State, Timing, interrupt_handler};
use crate::host::Host;

const UI_PRELUDE: &str = include_str!("../prelude/ui.luau");
const API_PRELUDE: &str = include_str!("../prelude/api.luau");
const REQUIRE_PRELUDE: &str = include_str!("../prelude/require.luau");
const BASE_PRELUDE: &str = include_str!("../prelude/base.luau");

/// The factories of the trusted preludes.
pub(crate) struct Prelude {
    pub wrap: Function,
    pub question: Function,
    pub ai: Function,
    pub fenv: Function,
    pub require: Function,
}

/// A fresh VM over `host`: sandboxed, with the preludes run.
pub(crate) fn create(host: Rc<RefCell<dyn Host>>, limits: Limits) -> Result<Rc<Shared>, String> {
    let fail = |what: &str, e: mlua::Error| format!("{what}: {}", super::error_message(&e));
    // The standard library is sandbox-safe (no io, os.execute, loadstring, require; debug has only
    // info and traceback); print writes to stdout, so each extension gets its own (brulion.log).
    let libs = StdLib::COROUTINE
        | StdLib::TABLE
        | StdLib::OS
        | StdLib::STRING
        | StdLib::UTF8
        | StdLib::BIT
        | StdLib::MATH
        | StdLib::BUFFER
        | StdLib::VECTOR
        | StdLib::DEBUG;
    let lua = Lua::new_with(libs, LuaOptions::default())
        .map_err(|e| fail("could not create the Luau VM", e))?;
    // Luau 0.748 resolves the imports of a chunk (a global read like `_G` or `pcall`, compiled
    // as GETIMPORT) against the globals of the thread that loads it, never against the chunk's
    // own environment, and compiles a call of the global `pcall` / `xpcall` as FASTPCALL, which
    // runs the builtin and ignores the global. An extension's `_G` is its own environment and
    // `pcall` is the wrapper that notices a memory error, so those three are looked up at run
    // time, in the environment (the patched 0.743 of the C++ resolved imports in it).
    lua.set_compiler(mlua::chunk::Compiler::new().set_mutable_globals(["_G", "pcall", "xpcall"]));
    let timing = Rc::new(Timing::new());
    lua.set_interrupt(interrupt_handler(timing.clone()));

    let globals = lua.globals();
    for name in [
        "print",
        "require",
        "loadstring",
        "getfenv",
        "setfenv",
        "dofile",
        "load",
    ] {
        globals
            .raw_set(name, Value::Nil)
            .map_err(|e| fail("globals", e))?;
    }

    // What the sandbox must not close before it is made: the wrappers of pcall and of the plain
    // search.
    let flag = {
        let timing = timing.clone();
        lua.create_function(move |_, ()| {
            timing.out_of_memory.set(true);
            Ok(())
        })
        .map_err(|e| fail("brulion.base", e))?
    };
    let find_plain = lua
        .create_function(
            |_, (s, pattern, init): (mlua::LuaString, mlua::LuaString, Option<f64>)| {
                let hay_bytes = s.as_bytes();
                let needle_bytes = pattern.as_bytes();
                let hay: &[u8] = &hay_bytes;
                let needle: &[u8] = &needle_bytes;
                let len = hay.len() as i64;
                let mut start = init.map_or(1, |n| if n.is_nan() { 1 } else { n as i64 });
                if start < 0 {
                    start = (len + start + 1).max(1);
                } else if start == 0 {
                    start = 1;
                }
                if start > len + 1 {
                    return Ok(MultiValue::from_vec(vec![Value::Nil]));
                }
                let from = (start - 1) as usize;
                match crate::search::find(&hay[from..], needle) {
                    Some(at) => {
                        let first = (from + at + 1) as f64;
                        let last = (from + at + needle.len()) as f64;
                        Ok(MultiValue::from_vec(vec![
                            Value::Number(first),
                            Value::Number(last),
                        ]))
                    }
                    None => Ok(MultiValue::from_vec(vec![Value::Nil])),
                }
            },
        )
        .map_err(|e| fail("brulion.base", e))?;
    let base: Function = lua
        .load(BASE_PRELUDE)
        .set_name("=brulion.base")
        .call(())
        .map_err(|e| fail("brulion.base", e))?;
    base.call::<()>((flag, find_plain))
        .map_err(|e| fail("brulion.base", e))?;

    // Every library table, the string metatable and the globals: read-only.
    lua.sandbox(true).map_err(|e| fail("sandbox", e))?;

    let ui: Table = lua
        .load(UI_PRELUDE)
        .set_name("=brulion.ui")
        .call(())
        .map_err(|e| fail("brulion.ui", e))?;
    let api: Table = lua
        .load(API_PRELUDE)
        .set_name("=brulion.api")
        .call(())
        .map_err(|e| fail("brulion.api", e))?;
    let require: Function = lua
        .load(REQUIRE_PRELUDE)
        .set_name("=brulion.require")
        .call(())
        .map_err(|e| fail("brulion.require", e))?;
    let get = |name: &str| -> Result<Function, String> {
        api.raw_get::<Function>(name)
            .map_err(|e| fail("brulion.api", e))
    };
    let prelude = Prelude {
        wrap: get("wrap")?,
        question: get("question")?,
        ai: get("ai")?,
        fenv: get("fenv")?,
        require,
    };
    Ok(Rc::new(Shared {
        lua,
        host,
        st: RefCell::new(State {
            next_hook: 1,
            next_call: 0,
            ..State::default()
        }),
        timing,
        limits: Cell::new(limits),
        ui,
        prelude,
    }))
}

impl Shared {
    /// An extension's environment: own globals (reads fall through to the library), its `brulion`
    /// and `print`.
    pub(crate) fn make_environment(self: &Rc<Self>, extension: &str) -> mlua::Result<Table> {
        let lua = &self.lua;
        let env = lua.create_table()?;
        let meta = lua.create_table()?;
        meta.raw_set("__index", lua.globals())?;
        meta.raw_set("__metatable", "locked")?;
        meta.set_readonly(true);
        env.set_metatable(Some(meta))?;

        let brulion = lua.create_table()?;
        crate::engine::api::install(self, extension, &brulion)?;
        brulion.raw_set("ui", self.ui.clone())?;
        brulion.set_readonly(true);
        // `b` is the old, short name of the same table: pages written before keep working.
        env.raw_set("b", brulion.clone())?;
        env.raw_set("brulion", brulion)?;
        env.raw_set(
            "print",
            self.api_function(extension, "print", 0, crate::engine::api::print)?,
        )?;
        let (getfenv, setfenv): (Function, Function) = self.prelude.fenv.call(env.clone())?;
        env.raw_set("getfenv", getfenv)?;
        env.raw_set("setfenv", setfenv)?;
        env.raw_set("_G", env.clone())?;
        // Nothing in the environment shadows a library: builtins may be resolved at load time.
        env.set_safeenv(true);
        Ok(env)
    }
}

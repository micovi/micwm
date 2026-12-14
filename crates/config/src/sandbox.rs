//! The restricted Lua state a config runs in.

use std::cell::Cell;
use std::rc::Rc;

use mlua::{HookTriggers, Lua, LuaOptions, MultiValue, StdLib, Value, VmState};

use crate::context::Context;
use crate::error::ErrorKind;
use crate::{INSTRUCTION_LIMIT, MEMORY_LIMIT_MIB};

/// How many instructions run between two checks of the instruction count.
const HOOK_INTERVAL: u32 = 10_000;

/// Lua code that narrows two base functions before the config runs.
///
/// `load` accepts source text only, whatever mode the caller asks for. An absent
/// environment argument must stay absent: `load` treats an explicit `nil` differently.
///
/// `setmetatable` refuses a metatable with `__gc`. Lua switches hooks off while a
/// finalizer runs, so an endless loop in one would escape the instruction limit. An
/// object is marked for finalization only when `__gc` is present at the time
/// `setmetatable` is called, and Lua reads the field without metamethods.
const RESTRICT_BASE: &str = r"
local load_, select_ = load, select
load = function(chunk, name, _, ...)
  if select_('#', ...) == 0 then
    return load_(chunk, name, 't')
  end
  return load_(chunk, name, 't', ...)
end

local setmetatable_, rawget_, type_, error_ = setmetatable, rawget, type, error
setmetatable = function(object, metatable)
  if type_(metatable) == 'table' and rawget_(metatable, '__gc') ~= nil then
    error_('a metatable with `__gc` cannot be used in a config', 2)
  end
  return setmetatable_(object, metatable)
end
";

/// Creates a state with the base library (without file loading, bytecode, and
/// finalizers) and the `table`, `string`, `math`, and `utf8` libraries, limited in
/// memory and run time.
///
/// Without the `package` library there is no `require`, no `package.loadlib`, and no
/// way to load a C module. Without the `coroutine` library all code runs on the main
/// thread, which is the one the instruction hook watches.
pub(crate) fn new_state(ctx: &Rc<Context>) -> mlua::Result<Lua> {
    let libs = StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8;
    let lua = Lua::new_with(libs, LuaOptions::default())?;
    let globals = lua.globals();
    globals.set("dofile", Value::Nil)?;
    globals.set("loadfile", Value::Nil)?;
    lua.load(RESTRICT_BASE).set_name("=sandbox").exec()?;
    lua.set_memory_limit(MEMORY_LIMIT_MIB << 20)?;
    limit_instructions(&lua, ctx)?;
    Ok(lua)
}

/// Stops the config with [`ErrorKind::InstructionLimit`] once it has run for
/// [`INSTRUCTION_LIMIT`] instructions.
///
/// The error is raised again at every later check, and `pcall` and `xpcall` raise it
/// when they return, so Lua code cannot catch it and carry on.
fn limit_instructions(lua: &Lua, ctx: &Rc<Context>) -> mlua::Result<()> {
    let exceeded = Rc::new(Cell::new(false));
    let kind = || ErrorKind::InstructionLimit {
        limit: INSTRUCTION_LIMIT,
    };
    for name in ["pcall", "xpcall"] {
        let original: mlua::Function = lua.globals().get(name)?;
        let exceeded = Rc::clone(&exceeded);
        let ctx = Rc::clone(ctx);
        let wrapper = lua.create_function(move |lua, arguments: MultiValue| {
            let results = original.call::<MultiValue>(arguments)?;
            if exceeded.get() {
                return Err(ctx.error(lua, kind()));
            }
            Ok(results)
        })?;
        lua.globals().set(name, wrapper)?;
    }
    let executed = Cell::new(0_u64);
    let ctx = Rc::clone(ctx);
    let triggers = HookTriggers::new().every_nth_instruction(HOOK_INTERVAL);
    lua.set_hook(triggers, move |_, debug| {
        executed.set(executed.get().saturating_add(u64::from(HOOK_INTERVAL)));
        if executed.get() < INSTRUCTION_LIMIT {
            return Ok(VmState::Continue);
        }
        exceeded.set(true);
        let line = debug
            .current_line()
            .and_then(|line| u32::try_from(line).ok());
        Err(ctx.error_at(line, kind()))
    })
}

//! The sandbox and the limits.

use std::time::{Duration, Instant};

use super::{assert_error, err, ok};
use crate::{ErrorKind, INSTRUCTION_LIMIT, MEMORY_LIMIT_MIB};

fn runtime_message(source: &str) -> String {
    let error = err(source);
    let ErrorKind::Runtime(message) = error.kind else {
        panic!("not a runtime error: {error}");
    };
    message
}

#[test]
fn unsafe_libraries_are_absent() {
    for name in [
        "os",
        "io",
        "debug",
        "package",
        "coroutine",
        "dofile",
        "loadfile",
    ] {
        ok(&format!("assert({name} == nil, '{name} is available')"));
    }
}

#[test]
fn os_execute_is_unavailable() {
    let message = runtime_message("os.execute('true')");
    assert_eq!(message, "attempt to index a nil value (global 'os')");
}

#[test]
fn io_open_is_unavailable() {
    let message = runtime_message("local f = io.open('/etc/passwd')");
    assert_eq!(message, "attempt to index a nil value (global 'io')");
}

#[test]
fn debug_is_unavailable() {
    let message = runtime_message("debug.getregistry()");
    assert_eq!(message, "attempt to index a nil value (global 'debug')");
}

#[test]
fn package_loadlib_is_unavailable() {
    let message = runtime_message("package.loadlib('/usr/lib/libc.dylib', 'system')");
    assert_eq!(message, "attempt to index a nil value (global 'package')");
}

#[test]
fn require_knows_only_micwm() {
    for name in [
        "os",
        "io",
        "debug",
        "package",
        "string",
        "socket",
        "micwm.extra",
    ] {
        let error = err(&format!("\nlocal lib = require('{name}')"));
        let message = format!("module `{name}` is not available; only `micwm` can be required");
        assert_error(&error, Some(2), &ErrorKind::Runtime(message));
    }
    let error = err("require(nil)");
    let kind = ErrorKind::WrongType {
        what: "the argument of `require`".to_owned(),
        expected: "a string",
        found: "nil",
    };
    assert_error(&error, Some(1), &kind);
}

#[test]
fn safe_libraries_are_available() {
    ok(r#"
        assert(string.upper("a") == "A")
        assert(("x"):rep(3) == "xxx")
        assert(table.concat({ "a", "b" }, "-") == "a-b")
        assert(math.max(1, 2) == 2)
        assert(utf8.char(228) == "ä")
        assert(tostring(1) == "1" and tonumber("2") == 2)
        assert(select('#', 1, 2) == 2 and type(next) == "function")
        local ok, message = pcall(error, "caught")
        assert(not ok and message == "caught")
        assert(xpcall(function() return true end, function(e) return e end))
    "#);
}

#[test]
fn load_takes_source_text() {
    ok(r#"
        local f = assert(load("return 1 + 1"))
        assert(f() == 2)
        local g = assert(load("return x", "chunk", "t", { x = 5 }))
        assert(g() == 5)
        local parts = { "return ", "7" }
        local i = 0
        local h = assert(load(function() i = i + 1 return parts[i] end))
        assert(h() == 7)
    "#);
}

#[test]
fn load_rejects_bytecode() {
    ok(r#"
        local bytecode = string.dump(function() return 1 end)
        for _, mode in ipairs({ "b", "bt", "t" }) do
          local f, message = load(bytecode, "chunk", mode)
          assert(f == nil, "bytecode was loaded with mode " .. mode)
          assert(message:find("binary"), message)
        end
        assert(load(bytecode) == nil)
    "#);
}

#[test]
fn bytecode_config_is_rejected() {
    let error = err("\u{1b}Lua");
    let ErrorKind::Syntax(_) = error.kind else {
        panic!("not a syntax error: {error}");
    };
}

#[test]
fn endless_loop_is_stopped() {
    let start = Instant::now();
    let error = err("local n = 0\nwhile true do\n  n = n + 1\nend");
    let kind = ErrorKind::InstructionLimit {
        limit: INSTRUCTION_LIMIT,
    };
    assert_eq!(error.kind, kind);
    assert!(error.line.is_some_and(|line| (2..=4).contains(&line)));
    assert!(error.to_string().contains("endless loop"), "{error}");
    assert!(start.elapsed() < Duration::from_secs(60));
}

#[test]
fn endless_loop_cannot_hide_behind_pcall() {
    let kind = ErrorKind::InstructionLimit {
        limit: INSTRUCTION_LIMIT,
    };
    let error = err("while true do pcall(function() while true do end end) end");
    assert_eq!(error.kind, kind);
    let error = err("local function id(e) return e end\n\
         while true do xpcall(function() while true do end end, id) end");
    assert_eq!(error.kind, kind);
    let error = err("pcall(function() while true do end end)\nrequire('micwm').set { gaps = 1 }");
    assert_eq!(error.kind, kind);
}

#[test]
fn endless_loop_in_a_close_handler_is_stopped() {
    let error = err(
        "local handler = setmetatable({}, { __close = function() while true do end end })\n\
         do local guard <close> = handler end",
    );
    let limit = INSTRUCTION_LIMIT;
    assert_eq!(error.kind, ErrorKind::InstructionLimit { limit });
}

#[test]
fn finalizers_are_unavailable() {
    let message = "a metatable with `__gc` cannot be used in a config".to_owned();
    let error = err("\nsetmetatable({}, { __gc = function() while true do end end })");
    assert_error(&error, Some(2), &ErrorKind::Runtime(message.clone()));
    let error = err("local mt = { __gc = true }\nsetmetatable({}, mt)");
    assert_error(&error, Some(2), &ErrorKind::Runtime(message.clone()));
    // The metatable of a caught error value has `__gc`; it cannot be reused either.
    let error = err("local _, e = pcall(require, 'x')\n\
         local mt = getmetatable(e)\n\
         if type(mt) == 'table' then setmetatable({}, mt) end\n\
         error('no finalizer was set')");
    let ErrorKind::Runtime(text) = &error.kind else {
        panic!("not a runtime error: {error}");
    };
    assert!(*text == message || text == "no finalizer was set", "{text}");
}

#[test]
fn a_finalizer_added_after_setmetatable_never_runs() {
    ok("local mt = {}\n\
        local object = setmetatable({}, mt)\n\
        mt.__gc = function() while true do end end\n\
        object = nil\n\
        collectgarbage()");
}

#[test]
fn metatables_without_finalizers_work() {
    ok(
        "local t = setmetatable({}, { __index = function(_, key) return key .. '!' end })\n\
        assert(t.a == 'a!')\n\
        assert(getmetatable(t).__index)",
    );
}

#[test]
fn endless_recursion_is_stopped() {
    let error = err("local function f() return 1 + f() end\nf()");
    // Which limit is hit first depends on the size of a Lua stack frame.
    if let ErrorKind::Runtime(message) = &error.kind {
        assert!(message.contains("stack overflow"), "{message}");
    } else {
        let limit_mib = MEMORY_LIMIT_MIB;
        assert_eq!(error.kind, ErrorKind::MemoryLimit { limit_mib });
    }
}

#[test]
fn memory_is_limited() {
    let error = err("local t = {}\nfor i = 1, 1e9 do t[i] = string.rep('x', 1e6) .. i end");
    let kind = ErrorKind::MemoryLimit {
        limit_mib: MEMORY_LIMIT_MIB,
    };
    assert_eq!(error.kind, kind);
    let error = err("local s = string.rep('x', 1e9)");
    assert_eq!(error.kind, kind);
}

#[test]
fn a_long_valid_config_is_within_the_limits() {
    ok(r#"
        local m = require("micwm")
        local total = 0
        for i = 1, 100000 do total = total + i end
        m.set { gaps = total % 10 }
    "#);
}

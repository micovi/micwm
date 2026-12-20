//! The `micwm` Lua module: `set`, `bind`, `mode`, `rule`, and the `require` that
//! returns it.

use std::rc::Rc;

use micwm_core::target::is_name;
use micwm_core::{
    BorderColor, BorderStyle, Command, DEFAULT_MODE, KeyChord, LayoutKind, Rule, Settings,
    UpdateCheck,
};
use mlua::{Lua, MultiValue, Table, Value};

use crate::context::{Context, caller_line};
use crate::error::ErrorKind;
use crate::locked::SettingKey;
use crate::value::Reader;

/// The name `require` accepts.
const MODULE: &str = "micwm";
const SET_FIELDS: &[&str] = &["gaps", "default_layout", "update_check", "border", "hud"];
const BORDER_FIELDS: &[&str] = &["width", "radius", "color"];
const RULE_FIELDS: &[&str] = &["app", "float", "workspace"];
const MODE_NAME: &str = "a mode name (one word without `:`, not `focused`, no leading `#`)";
const WORKSPACE_NAME: &str =
    "a workspace name (one word without `:`, not `focused`, no leading `#`)";

/// Defines the global `require`, which returns the module for `"micwm"` only.
pub(crate) fn install(lua: &Lua, ctx: &Rc<Context>) -> mlua::Result<()> {
    let module = create(lua, ctx)?;
    let ctx = Rc::clone(ctx);
    let require = lua.create_function(move |lua, name: Value| {
        let reader = Reader { ctx: &ctx, lua };
        let name = reader.string(&name, "the argument of `require`")?;
        if name != MODULE {
            let message =
                format!("module `{name}` is not available; only `{MODULE}` can be required");
            return Err(reader.error(ErrorKind::Runtime(message)));
        }
        Ok(module.clone())
    })?;
    lua.globals().set("require", require)
}

fn create(lua: &Lua, ctx: &Rc<Context>) -> mlua::Result<Table> {
    let module = lua.create_table()?;
    let shared = Rc::clone(ctx);
    let function = lua.create_function(move |lua, argument: Value| {
        set(&Reader { ctx: &shared, lua }, &argument)
    })?;
    module.set("set", function)?;
    let shared = Rc::clone(ctx);
    let function = lua.create_function(move |lua, (key, command): (Value, Value)| {
        bind(&Reader { ctx: &shared, lua }, &key, &command)
    })?;
    module.set("bind", function)?;
    let shared = Rc::clone(ctx);
    let function = lua.create_function(move |lua, (name, body): (Value, Value)| {
        mode(&Reader { ctx: &shared, lua }, &name, &body)
    })?;
    module.set("mode", function)?;
    let shared = Rc::clone(ctx);
    let function = lua.create_function(move |lua, argument: Value| {
        rule(&Reader { ctx: &shared, lua }, &argument)
    })?;
    module.set("rule", function)?;
    Ok(module)
}

fn set(reader: &Reader, argument: &Value) -> mlua::Result<()> {
    let mut settings = reader.ctx.builder.borrow().config.settings.clone();
    let mut keys = Vec::new();
    for (field, value) in reader.fields(argument, "set", SET_FIELDS)? {
        keys.push(assign(reader, &mut settings, &field, &value)?);
    }
    let mut builder = reader.ctx.builder.borrow_mut();
    builder.config.settings = settings;
    builder.locked.settings.extend(keys);
    Ok(())
}

/// Reads one field of `set` into `settings` and returns the setting it assigned.
/// `field` is one of [`SET_FIELDS`].
fn assign(
    reader: &Reader,
    settings: &mut Settings,
    field: &str,
    value: &Value,
) -> mlua::Result<SettingKey> {
    let what = format!("`{field}` in `set`");
    if field == "gaps" {
        let number = reader.integer(value, &what)?;
        let expected = "a whole number from 0 to 4294967295";
        settings.gaps = u32::try_from(number)
            .map_err(|_| reader.invalid(&what, &number.to_string(), expected))?;
        Ok(SettingKey::Gaps)
    } else if field == "border" {
        settings.border = border(reader, value)?;
        Ok(SettingKey::Border)
    } else if field == "hud" {
        settings.hud = reader.boolean(value, &what)?;
        Ok(SettingKey::Hud)
    } else if field == "update_check" {
        let text = reader.string(value, &what)?;
        settings.update_check = match text.as_str() {
            "daily" => UpdateCheck::Daily,
            "manual" => UpdateCheck::Manual,
            other => return Err(reader.invalid(&what, other, "\"daily\" or \"manual\"")),
        };
        Ok(SettingKey::UpdateCheck)
    } else {
        let text = reader.string(value, &what)?;
        settings.default_layout = text
            .parse::<LayoutKind>()
            .map_err(|_| reader.invalid(&what, &text, "\"bsp\" or \"niri\""))?;
        Ok(SettingKey::DefaultLayout)
    }
}

/// `true`, `false`, or a table with any of `width`, `radius` and `color`.
fn border(reader: &Reader, value: &Value) -> mlua::Result<Option<BorderStyle>> {
    let what = "`border` in `set`";
    if let Value::Boolean(on) = value {
        return Ok(on.then(BorderStyle::default));
    }
    if !value.is_table() {
        let found = crate::value::type_of(value);
        return Err(reader.invalid(what, found, "a boolean or a table"));
    }
    let mut style = BorderStyle::default();
    for (field, value) in reader.fields(value, "border", BORDER_FIELDS)? {
        let what = format!("`{field}` in `border`");
        if field == "color" {
            let text = reader.string(&value, &what)?;
            style.color = border_color(&text)
                .ok_or_else(|| reader.invalid(&what, &text, "\"accent\" or \"#rrggbb\""))?;
        } else if field == "width" {
            style.width = ranged(reader, &value, &what, BorderStyle::WIDTHS, "1 to 20")?;
        } else {
            style.radius = ranged(reader, &value, &what, BorderStyle::RADII, "0 to 40")?;
        }
    }
    Ok(Some(style))
}

fn ranged(
    reader: &Reader,
    value: &Value,
    what: &str,
    range: std::ops::RangeInclusive<u32>,
    expected: &'static str,
) -> mlua::Result<u32> {
    let number = reader.integer(value, what)?;
    u32::try_from(number)
        .ok()
        .filter(|number| range.contains(number))
        .ok_or_else(|| reader.invalid(what, &number.to_string(), expected))
}

/// `"accent"` or `"#rrggbb"` in either case.
pub(crate) fn border_color(text: &str) -> Option<BorderColor> {
    if text == "accent" {
        return Some(BorderColor::Accent);
    }
    let hex = text.strip_prefix('#').filter(|hex| hex.len() == 6)?;
    let channel = |index: usize| u8::from_str_radix(hex.get(index..index + 2)?, 16).ok();
    Some(BorderColor::Rgb {
        red: channel(0)?,
        green: channel(2)?,
        blue: channel(4)?,
    })
}

fn bind(reader: &Reader, key: &Value, command: &Value) -> mlua::Result<()> {
    let key = reader.string(key, "argument 1 of `bind` (the key)")?;
    let text = reader.string(command, "argument 2 of `bind` (the command)")?;
    let chord: KeyChord = key
        .parse()
        .map_err(|error| reader.error(ErrorKind::InvalidKey(error)))?;
    let command: Command = text.parse().map_err(|error| {
        let command = text.clone();
        reader.error(ErrorKind::InvalidCommand { command, error })
    })?;
    let line = caller_line(reader.lua);
    let mut builder = reader.ctx.builder.borrow_mut();
    let mode = builder
        .mode
        .clone()
        .unwrap_or_else(|| DEFAULT_MODE.to_owned());
    let slot = (mode, chord);
    if let Some(first_line) = builder.binding_lines.get(&slot) {
        let (mode, chord) = &slot;
        return Err(reader.ctx.error_at(
            line,
            ErrorKind::DuplicateBinding {
                mode: mode.clone(),
                key: chord.to_string(),
                first_line: *first_line,
            },
        ));
    }
    if let Command::Mode(target) = &command {
        builder.mode_targets.push((target.clone(), line));
    }
    builder.config.bind(&slot.0, slot.1.clone(), command);
    builder.binding_lines.insert(slot, line);
    Ok(())
}

fn mode(reader: &Reader, name: &Value, body: &Value) -> mlua::Result<()> {
    let what = "argument 1 of `mode` (the name)";
    let name = reader.string(name, what)?;
    if !is_name(&name) {
        return Err(reader.invalid(what, &name, MODE_NAME));
    }
    let body = reader.function(body, "argument 2 of `mode` (the callback)")?;
    {
        let mut builder = reader.ctx.builder.borrow_mut();
        if builder.mode.is_some() {
            return Err(reader.error(ErrorKind::NestedMode));
        }
        builder.config.bindings.entry(name.clone()).or_default();
        builder.mode = Some(name);
    }
    let result = body.call::<MultiValue>(());
    reader.ctx.builder.borrow_mut().mode = None;
    result.map(|_| ())
}

fn rule(reader: &Reader, argument: &Value) -> mlua::Result<()> {
    let mut app = None;
    let mut float = None;
    let mut workspace = None;
    for (field, value) in reader.fields(argument, "rule", RULE_FIELDS)? {
        let what = format!("`{field}` in `rule`");
        if field == "app" {
            let text = reader.string(&value, &what)?;
            if text.is_empty() {
                return Err(reader.invalid(&what, &text, "a bundle ID"));
            }
            app = Some(text);
        } else if field == "float" {
            float = Some(reader.boolean(&value, &what)?);
        } else {
            let text = reader.string(&value, &what)?;
            if !is_name(&text) {
                return Err(reader.invalid(&what, &text, WORKSPACE_NAME));
            }
            workspace = Some(text);
        }
    }
    let Some(app) = app else {
        return Err(reader.error(ErrorKind::MissingField {
            function: "rule",
            field: "app",
        }));
    };
    let rule = Rule {
        app,
        float,
        workspace,
    };
    let mut builder = reader.ctx.builder.borrow_mut();
    if rule.workspace.is_some() {
        builder.locked.apps.insert(rule.app.to_ascii_lowercase());
    }
    builder.config.rules.push(rule);
    Ok(())
}

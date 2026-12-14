//! Reading Lua values with errors that name what was expected.

use mlua::{Lua, Table, Value};

use crate::context::Context;
use crate::error::ErrorKind;

/// The type of a value as `type` and `math.type` name it.
pub(crate) fn type_of(value: &Value) -> &'static str {
    if let Value::Integer(_) = value {
        return "integer";
    }
    if let Value::Number(_) = value {
        return "float";
    }
    value.type_name()
}

fn wrong_type(what: &str, expected: &'static str, value: &Value) -> ErrorKind {
    ErrorKind::WrongType {
        what: what.to_owned(),
        expected,
        found: type_of(value),
    }
}

/// Reads values on behalf of one call of a `micwm` function.
pub(crate) struct Reader<'a> {
    pub(crate) ctx: &'a Context,
    pub(crate) lua: &'a Lua,
}

impl Reader<'_> {
    /// An error at the line of the call.
    pub(crate) fn error(&self, kind: ErrorKind) -> mlua::Error {
        self.ctx.error(self.lua, kind)
    }

    /// An error about a value that has the right type.
    pub(crate) fn invalid(&self, what: &str, value: &str, expected: &'static str) -> mlua::Error {
        self.error(ErrorKind::InvalidValue {
            what: what.to_owned(),
            value: value.to_owned(),
            expected,
        })
    }

    pub(crate) fn string(&self, value: &Value, what: &str) -> mlua::Result<String> {
        let Value::String(text) = value else {
            return Err(self.error(wrong_type(what, "a string", value)));
        };
        Ok(text.to_string_lossy())
    }

    pub(crate) fn boolean(&self, value: &Value, what: &str) -> mlua::Result<bool> {
        let Value::Boolean(flag) = value else {
            return Err(self.error(wrong_type(what, "a boolean", value)));
        };
        Ok(*flag)
    }

    pub(crate) fn integer(&self, value: &Value, what: &str) -> mlua::Result<i64> {
        let Value::Integer(number) = value else {
            return Err(self.error(wrong_type(what, "a whole number", value)));
        };
        Ok(*number)
    }

    pub(crate) fn table<'v>(&self, value: &'v Value, what: &str) -> mlua::Result<&'v Table> {
        let Value::Table(table) = value else {
            return Err(self.error(wrong_type(what, "a table", value)));
        };
        Ok(table)
    }

    pub(crate) fn function<'v>(
        &self,
        value: &'v Value,
        what: &str,
    ) -> mlua::Result<&'v mlua::Function> {
        let Value::Function(function) = value else {
            return Err(self.error(wrong_type(what, "a function", value)));
        };
        Ok(function)
    }

    /// The fields of the table argument of `function`, each checked against `expected`.
    pub(crate) fn fields(
        &self,
        argument: &Value,
        function: &'static str,
        expected: &'static [&'static str],
    ) -> mlua::Result<Vec<(String, Value)>> {
        let table = self.table(argument, &format!("the argument of `{function}`"))?;
        let mut fields = Vec::new();
        for pair in table.pairs::<Value, Value>() {
            let (key, value) = pair?;
            let field = if let Value::String(name) = &key {
                name.to_string_lossy()
            } else {
                key.to_string()?
            };
            if !expected.contains(&field.as_str()) {
                return Err(self.error(ErrorKind::UnknownField {
                    function,
                    field,
                    expected,
                }));
            }
            fields.push((field, value));
        }
        Ok(fields)
    }
}

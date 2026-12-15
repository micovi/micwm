//! Valid configs.

use std::collections::BTreeMap;

use micwm_core::{Command, Config, DEFAULT_MODE, KeyChord, LayoutKind, Rule, Settings};

use super::ok;

/// The example of the design spec, verbatim.
const SPEC_EXAMPLE: &str = r#"local m = require("micwm")

m.set { gaps = 8, default_layout = "bsp" }

m.bind("alt-h", "focus left")
m.bind("alt-shift-h", "move left")
for i = 1, 9 do
  m.bind("alt-" .. i, "workspace " .. i)
  m.bind("alt-shift-" .. i, "move-to-workspace " .. i)
end

m.mode("resize", function()
  m.bind("h", "resize left 5")
  m.bind("escape", "mode default")
end)

m.rule { app = "com.apple.finder", float = true }
m.rule { app = "com.spotify.client", workspace = "media" }
"#;

fn bindings(pairs: &[(&str, &str)]) -> BTreeMap<KeyChord, Command> {
    let mut map = BTreeMap::new();
    for (key, command) in pairs {
        map.insert(key.parse().unwrap(), command.parse().unwrap());
    }
    map
}

#[test]
fn spec_example_loads() {
    let mut default = bindings(&[("alt-h", "focus left"), ("alt-shift-h", "move left")]);
    for i in 1..=9 {
        default.extend(bindings(&[
            (&format!("alt-{i}"), &format!("workspace {i}")),
            (&format!("alt-shift-{i}"), &format!("move-to-workspace {i}")),
        ]));
    }
    let resize = bindings(&[("h", "resize left 5"), ("escape", "mode default")]);
    let expected = Config {
        settings: Settings {
            gaps: 8,
            default_layout: LayoutKind::Bsp,
            ..Settings::default()
        },
        bindings: BTreeMap::from([
            (DEFAULT_MODE.to_owned(), default),
            ("resize".to_owned(), resize),
        ]),
        rules: vec![
            Rule {
                app: "com.apple.finder".to_owned(),
                float: Some(true),
                workspace: None,
            },
            Rule {
                app: "com.spotify.client".to_owned(),
                float: None,
                workspace: Some("media".to_owned()),
            },
        ],
    };
    assert_eq!(ok(SPEC_EXAMPLE), expected);
}

#[test]
fn empty_config_is_the_core_default() {
    assert_eq!(ok(""), Config::default());
    assert_eq!(ok("local m = require('micwm')"), Config::default());
}

#[test]
fn set_changes_only_the_fields_given() {
    let config = ok("local m = require('micwm')\nm.set { gaps = 0 }");
    assert_eq!(config.settings.gaps, 0);
    assert_eq!(config.settings.default_layout, LayoutKind::Bsp);
    let config = ok("local m = require('micwm')\nm.set { default_layout = 'niri' }\nm.set {}");
    assert_eq!(config.settings.gaps, 8);
    assert_eq!(config.settings.default_layout, LayoutKind::Niri);
}

#[test]
fn bind_outside_a_mode_callback_is_the_default_mode() {
    let config = ok(r#"
        local m = require("micwm")
        m.bind("alt-a", "zoom")
        m.mode("other", function() m.bind("a", "float") end)
        m.bind("alt-b", "close")
    "#);
    assert_eq!(
        config.bindings[DEFAULT_MODE],
        bindings(&[("alt-a", "zoom"), ("alt-b", "close")])
    );
    assert_eq!(config.bindings["other"], bindings(&[("a", "float")]));
}

#[test]
fn a_mode_exists_without_bindings_and_can_be_extended() {
    let config = ok(r#"
        local m = require("micwm")
        m.bind("alt-e", "mode empty")
        m.mode("empty", function() end)
        m.mode("twice", function() m.bind("a", "zoom") end)
        m.mode("twice", function() m.bind("b", "float") end)
        m.mode("default", function() m.bind("c", "close") end)
    "#);
    assert!(config.has_mode("empty"));
    assert_eq!(
        config.bindings["twice"],
        bindings(&[("a", "zoom"), ("b", "float")])
    );
    assert_eq!(
        config.binding(DEFAULT_MODE, &"c".parse().unwrap()),
        Some(&Command::Close)
    );
}

#[test]
fn a_mode_may_be_defined_after_the_binding_that_enters_it() {
    let config = ok(r#"
        local m = require("micwm")
        m.bind("alt-r", "mode resize")
        m.mode("resize", function() m.bind("escape", "mode default") end)
    "#);
    assert!(config.has_mode("resize"));
}

#[test]
fn the_same_key_may_be_bound_in_two_modes() {
    let config = ok(r#"
        local m = require("micwm")
        m.bind("h", "focus left")
        m.mode("resize", function() m.bind("h", "resize left 5") end)
    "#);
    assert_eq!(config.bindings.len(), 2);
}

#[test]
fn lua_variables_functions_and_loops_work() {
    let config = ok(r#"
        local m = require("micwm")
        local mod = "alt"
        local directions = { h = "left", j = "down", k = "up", l = "right" }
        local function both(key, direction)
          m.bind(mod .. "-" .. key, "focus " .. direction)
          m.bind(string.format("%s-shift-%s", mod, key), "move " .. direction)
        end
        for key, direction in pairs(directions) do both(key, direction) end
        local names = {}
        for i = 1, 3 do table.insert(names, "w" .. math.floor(i)) end
        for i, name in ipairs(names) do m.bind("ctrl-" .. i, "workspace " .. name) end
        m.set { gaps = #names * 2 }
    "#);
    assert_eq!(config.bindings[DEFAULT_MODE].len(), 11);
    assert_eq!(config.settings.gaps, 6);
    assert_eq!(
        config.binding(DEFAULT_MODE, &"alt-shift-j".parse().unwrap()),
        Some(&"move down".parse().unwrap())
    );
    assert_eq!(
        config.binding(DEFAULT_MODE, &"ctrl-3".parse().unwrap()),
        Some(&Command::Workspace("w3".to_owned()))
    );
}

#[test]
fn rules_keep_their_order_and_optional_fields() {
    let config = ok(r#"
        local m = require("micwm")
        m.rule { app = "a.b", float = false, workspace = "w" }
        m.rule { app = "c.d" }
    "#);
    assert_eq!(
        config.rules,
        vec![
            Rule {
                app: "a.b".to_owned(),
                float: Some(false),
                workspace: Some("w".to_owned()),
            },
            Rule {
                app: "c.d".to_owned(),
                float: None,
                workspace: None,
            },
        ]
    );
}

#[test]
fn require_returns_the_same_module_each_time() {
    ok("assert(require('micwm') == require('micwm'))");
}

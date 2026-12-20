use proptest::prelude::*;

use super::*;
use crate::ids::{WindowId, WorkspaceId};

fn parse(text: &str) -> Result<Command, ParseError> {
    text.parse()
}

fn name(text: &str) -> String {
    text.to_owned()
}

#[test]
fn parses_every_spec_command() {
    let percent = Percent::new(5).unwrap();
    let cases = [
        (
            "focus left",
            Command::Focus(FocusTarget::Direction(Direction::Left)),
        ),
        (
            "focus right",
            Command::Focus(FocusTarget::Direction(Direction::Right)),
        ),
        (
            "focus up",
            Command::Focus(FocusTarget::Direction(Direction::Up)),
        ),
        (
            "focus down",
            Command::Focus(FocusTarget::Direction(Direction::Down)),
        ),
        ("focus next", Command::Focus(FocusTarget::Next)),
        ("focus prev", Command::Focus(FocusTarget::Prev)),
        (
            "focus window:12",
            Command::Focus(FocusTarget::Target(Target::Window(WindowId(12)))),
        ),
        (
            "focus finder",
            Command::Focus(FocusTarget::Target(Target::Name(name("finder")))),
        ),
        ("move left", Command::Move(Direction::Left)),
        ("swap #2", Command::Swap(Target::Position(2))),
        (
            "resize left 5",
            Command::Resize {
                direction: Direction::Left,
                percent,
            },
        ),
        ("zoom", Command::Zoom),
        ("float", Command::Float),
        ("split down", Command::Split(Direction::Down)),
        ("workspace 1", Command::Workspace(name("1"))),
        ("workspace web", Command::Workspace(name("web"))),
        ("workspace back", Command::WorkspaceBack),
        ("move-to-workspace 9", Command::MoveToWorkspace(name("9"))),
        (
            "move-to-workspace back",
            Command::MoveToWorkspace(name("back")),
        ),
        (
            "move-to-workspace 9 --follow",
            Command::MoveToWorkspaceFollow(name("9")),
        ),
        ("layout bsp", Command::Layout(LayoutKind::Bsp)),
        ("layout niri", Command::Layout(LayoutKind::Niri)),
        ("close", Command::Close),
        ("retile", Command::Retile),
        ("mode resize", Command::Mode(name("resize"))),
        (
            "exec open -a Terminal",
            Command::Exec(name("open -a Terminal")),
        ),
        ("shortcuts", Command::Shortcuts),
        (
            "focus-monitor left",
            Command::FocusMonitor(MonitorTarget::Direction(Direction::Left)),
        ),
        (
            "move-to-monitor next",
            Command::MoveToMonitor(MonitorTarget::Next),
        ),
        (
            "move-workspace-to-monitor prev",
            Command::MoveWorkspaceToMonitor(MonitorTarget::Prev),
        ),
    ];
    for (text, expected) in cases {
        assert_eq!(parse(text), Ok(expected.clone()), "{text}");
        assert_eq!(expected.to_string(), text);
    }
}

#[test]
fn monitor_commands_parse_and_print() {
    for text in [
        "focus-monitor left",
        "focus-monitor next",
        "move-to-monitor prev",
        "move-to-monitor down",
        "move-workspace-to-monitor right",
        "move-workspace-to-monitor up",
    ] {
        assert_eq!(text.parse::<Command>().unwrap().to_string(), text);
    }
    for command in [
        "focus-monitor",
        "move-to-monitor",
        "move-workspace-to-monitor",
    ] {
        assert_eq!(
            command.parse::<Command>(),
            Err(ParseError::MissingArgument {
                command,
                argument: "a direction, `next`, or `prev`",
            })
        );
    }
    assert_eq!(
        "focus-monitor sideways".parse::<Command>(),
        Err(ParseError::InvalidMonitorTarget("sideways".to_owned()))
    );
    assert_eq!(
        "move-to-monitor left right".parse::<Command>(),
        Err(ParseError::UnexpectedArgument("right".to_owned()))
    );
}

#[test]
fn monitor_targets_parse_and_print() {
    for text in ["left", "right", "up", "down", "next", "prev"] {
        assert_eq!(text.parse::<MonitorTarget>().unwrap().to_string(), text);
    }
    assert_eq!(
        "Next".parse::<MonitorTarget>(),
        Err(ParseError::InvalidMonitorTarget("Next".to_owned()))
    );
}

#[test]
fn whitespace_around_words_is_ignored() {
    assert_eq!(parse("  resize   up\t-10 "), parse("resize up -10"));
}

#[test]
fn errors_carry_the_offending_text() {
    let missing = |command, argument| ParseError::MissingArgument { command, argument };
    let cases = [
        ("", ParseError::Empty),
        ("   ", ParseError::Empty),
        ("exec", missing("exec", "a shell command")),
        ("exec   \t", missing("exec", "a shell command")),
        ("execute ls", ParseError::UnknownCommand(name("execute"))),
        ("Focus left", ParseError::UnknownCommand(name("Focus"))),
        (
            "focus",
            missing("focus", "a direction, `next`, `prev`, or a target"),
        ),
        (
            "focus window:x",
            ParseError::InvalidTarget(name("window:x")),
        ),
        ("move", missing("move", "a direction")),
        ("move north", ParseError::InvalidDirection(name("north"))),
        ("swap", missing("swap", "a target")),
        ("swap #0", ParseError::InvalidTarget(name("#0"))),
        ("resize left", missing("resize", "a percent")),
        ("resize left 0", ParseError::InvalidPercent(name("0"))),
        ("resize left 101", ParseError::InvalidPercent(name("101"))),
        ("resize left +5", ParseError::InvalidPercent(name("+5"))),
        ("resize left 5%", ParseError::InvalidPercent(name("5%"))),
        ("resize 5 left", ParseError::InvalidDirection(name("5"))),
        ("split", missing("split", "a direction")),
        ("workspace", missing("workspace", "a name")),
        (
            "workspace focused",
            ParseError::InvalidName(name("focused")),
        ),
        ("workspace a:b", ParseError::InvalidName(name("a:b"))),
        ("move-to-workspace #1", ParseError::InvalidName(name("#1"))),
        (
            "move-to-workspace --follow",
            missing("move-to-workspace", "a name"),
        ),
        (
            "move-to-workspace 2 --follow --follow",
            ParseError::UnexpectedArgument(name("--follow")),
        ),
        (
            "move-to-workspace --follow --follow 2",
            ParseError::UnexpectedArgument(name("--follow")),
        ),
        (
            "move-to-workspace 2 --stay",
            ParseError::UnexpectedArgument(name("--stay")),
        ),
        (
            "move-to-workspace --stay 2",
            ParseError::UnexpectedArgument(name("--stay")),
        ),
        (
            "workspace back 2",
            ParseError::UnexpectedArgument(name("2")),
        ),
        ("layout", missing("layout", "`bsp` or `niri`")),
        ("layout grid", ParseError::InvalidLayout(name("grid"))),
        ("mode", missing("mode", "a name")),
        ("zoom now", ParseError::UnexpectedArgument(name("now"))),
        ("shortcuts all", ParseError::UnexpectedArgument(name("all"))),
        (
            "close window:1",
            ParseError::UnexpectedArgument(name("window:1")),
        ),
        ("workspace a b", ParseError::UnexpectedArgument(name("b"))),
    ];
    for (text, expected) in cases {
        assert_eq!(parse(text), Err(expected), "{text:?}");
    }
}

#[test]
fn exec_keeps_the_rest_of_the_line_verbatim() {
    let line = "  exec  open -a \"Visual  Studio Code\" ; say 'hi'  ";
    assert_eq!(
        parse(line),
        Ok(Command::Exec(name(
            "open -a \"Visual  Studio Code\" ; say 'hi'"
        )))
    );
    assert_eq!(parse("exec\tls -l"), Ok(Command::Exec(name("ls -l"))));
}

#[test]
fn follow_flag_goes_before_or_after_the_name() {
    let follow = Command::MoveToWorkspaceFollow(name("web"));
    assert_eq!(parse("move-to-workspace --follow web"), Ok(follow.clone()));
    assert_eq!(parse("move-to-workspace web --follow"), Ok(follow));
}

#[test]
fn percent_bounds() {
    assert_eq!(Percent::new(0), None);
    assert_eq!(Percent::new(101), None);
    assert_eq!(Percent::new(-100).map(Percent::get), Some(-100));
    assert_eq!("-7".parse::<Percent>().map(Percent::get), Ok(-7));
}

#[test]
fn move_app_takes_a_bundle_id_and_a_workspace() {
    let moved = Command::MoveApp {
        app: name("com.spotify.client"),
        workspace: name("9"),
    };
    assert_eq!(parse("move-app com.spotify.client 9"), Ok(moved.clone()));
    assert_eq!(moved.to_string(), "move-app com.spotify.client 9");
    assert_eq!(
        parse("move-app"),
        Err(ParseError::MissingArgument {
            command: "move-app",
            argument: "a bundle ID",
        })
    );
    assert_eq!(
        parse("move-app com.spotify.client"),
        Err(ParseError::MissingArgument {
            command: "move-app",
            argument: "a name",
        })
    );
    assert_eq!(
        parse("move-app a b c"),
        Err(ParseError::UnexpectedArgument(name("c")))
    );
    assert_eq!(
        parse("move-app a focused"),
        Err(ParseError::InvalidName(name("focused")))
    );
}

fn direction() -> impl Strategy<Value = Direction> {
    prop::sample::select(Direction::ALL.to_vec())
}

fn word() -> impl Strategy<Value = String> {
    "[a-z0-9._-]{1,8}".prop_filter("a name", |text| is_name(text) && !text.starts_with("--"))
}

fn target() -> impl Strategy<Value = Target> {
    prop_oneof![
        Just(Target::Focused),
        any::<u32>().prop_map(|id| Target::Window(WindowId(id))),
        any::<u32>().prop_map(|id| Target::Workspace(WorkspaceId(id))),
        (1usize..1000).prop_map(Target::Position),
        word().prop_map(Target::Name),
    ]
}

fn focus_target() -> impl Strategy<Value = FocusTarget> {
    let reserved = |text: &String| {
        text.parse::<Direction>().is_err() && text.as_str() != "next" && text.as_str() != "prev"
    };
    prop_oneof![
        direction().prop_map(FocusTarget::Direction),
        Just(FocusTarget::Next),
        Just(FocusTarget::Prev),
        target()
            .prop_filter("not a focus keyword", move |target| reserved(
                &target.to_string()
            ))
            .prop_map(FocusTarget::Target),
    ]
}

fn monitor_target() -> impl Strategy<Value = MonitorTarget> {
    prop_oneof![
        direction().prop_map(MonitorTarget::Direction),
        Just(MonitorTarget::Next),
        Just(MonitorTarget::Prev),
    ]
}

fn command() -> impl Strategy<Value = Command> {
    let percent = prop_oneof![-100i32..0, 1i32..=100].prop_map(|p| Percent::new(p).unwrap());
    prop_oneof![
        focus_target().prop_map(Command::Focus),
        direction().prop_map(Command::Move),
        target().prop_map(Command::Swap),
        (direction(), percent)
            .prop_map(|(direction, percent)| Command::Resize { direction, percent }),
        Just(Command::Zoom),
        Just(Command::Float),
        direction().prop_map(Command::Split),
        word()
            .prop_filter("not `back`", |word| word != "back")
            .prop_map(Command::Workspace),
        Just(Command::WorkspaceBack),
        word().prop_map(Command::MoveToWorkspace),
        word().prop_map(Command::MoveToWorkspaceFollow),
        (word(), word()).prop_map(|(app, workspace)| Command::MoveApp { app, workspace }),
        monitor_target().prop_map(Command::FocusMonitor),
        monitor_target().prop_map(Command::MoveToMonitor),
        monitor_target().prop_map(Command::MoveWorkspaceToMonitor),
        prop::sample::select(vec![LayoutKind::Bsp, LayoutKind::Niri]).prop_map(Command::Layout),
        Just(Command::Close),
        Just(Command::Shortcuts),
        Just(Command::Settings),
        word().prop_map(Command::Mode),
        "[!-~]([ -~]{0,20}[!-~])?".prop_map(Command::Exec),
    ]
}

proptest! {
    #[test]
    fn display_round_trips(command in command()) {
        prop_assert_eq!(command.to_string().parse::<Command>(), Ok(command));
    }

    #[test]
    fn parsing_never_panics(text in "\\PC{0,40}") {
        let _ = text.parse::<Command>();
    }
}

#[test]
fn settings_takes_no_argument() {
    assert_eq!(parse("settings"), Ok(Command::Settings));
    assert_eq!(Command::Settings.to_string(), "settings");
    assert_eq!(
        parse("settings now"),
        Err(ParseError::UnexpectedArgument(name("now")))
    );
}

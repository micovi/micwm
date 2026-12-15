//! Where the window runs, so that the permission check is about micwm.app.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use micwm_macos::onboarding::Checker;

use super::Env;
use crate::cli::BUNDLE_ID;

/// How `micwm onboarding` shows the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    /// In this process.
    Here,
    /// In a new instance of this app bundle, through `open`.
    Open(PathBuf),
}

/// The app bundle the executable sits in (`<x>.app/Contents/MacOS/<exe>`).
#[must_use]
pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let shaped = macos.file_name() == Some(OsStr::new("MacOS"))
        && contents.file_name() == Some(OsStr::new("Contents"))
        && bundle.extension() == Some(OsStr::new("app"));
    shaped.then(|| bundle.to_path_buf())
}

/// Chooses where the window runs.
pub fn plan(env: &Env, exists: impl Fn(&Path) -> bool) -> Launch {
    if env.launched.as_deref() == Some(OsStr::new(BUNDLE_ID)) {
        return Launch::Here;
    }
    if let Some(bundle) = bundle_of(&env.exe) {
        return Launch::Open(bundle);
    }
    let installed = env
        .home
        .as_ref()
        .map(|home| home.join("Applications/micwm.app"));
    match installed {
        Some(app) if exists(&app) => Launch::Open(app),
        Some(_) | None => Launch::Here,
    }
}

/// Which app the check in this process answers for.
#[must_use]
pub fn checker(exe: &Path, launched: Option<&OsStr>) -> Checker {
    let ours = launched.is_none_or(|id| id == OsStr::new(BUNDLE_ID));
    if ours && let Some(bundle) = bundle_of(exe) {
        return Checker::App(bundle);
    }
    let host = launched.map_or_else(
        || "this terminal".to_owned(),
        |id| id.to_string_lossy().into_owned(),
    );
    Checker::Host(host)
}

/// The arguments of `/usr/bin/open` for the app.
#[must_use]
pub fn open_args(app: &Path) -> Vec<OsString> {
    vec![
        OsString::from("-n"),
        app.as_os_str().to_owned(),
        OsString::from("--args"),
        OsString::from("onboarding"),
    ]
}

#[cfg(test)]
mod tests {
    use std::ffi::{OsStr, OsString};
    use std::path::{Path, PathBuf};

    use super::*;

    const EXE_IN_APP: &str = "/Users/o/Applications/micwm.app/Contents/MacOS/micwm";
    const APP: &str = "/Users/o/Applications/micwm.app";

    #[test]
    fn the_bundle_is_found_from_the_executable() {
        assert_eq!(bundle_of(Path::new(EXE_IN_APP)), Some(PathBuf::from(APP)));
        assert_eq!(bundle_of(Path::new("/r/target/release/micwm")), None);
        assert_eq!(bundle_of(Path::new("micwm")), None);
    }

    fn env(exe: &str, launched: Option<&str>, home: Option<&str>) -> Env {
        Env {
            home: home.map(PathBuf::from),
            exe: PathBuf::from(exe),
            launched: launched.map(OsString::from),
        }
    }

    #[test]
    fn inside_the_app_it_runs_here() {
        let launch = plan(&env(EXE_IN_APP, Some(BUNDLE_ID), None), |_| true);
        assert_eq!(launch, Launch::Here);
    }

    #[test]
    fn from_a_terminal_it_opens_the_bundle_it_belongs_to() {
        let launch = plan(&env(EXE_IN_APP, Some("com.example.term"), None), |_| false);
        assert_eq!(launch, Launch::Open(PathBuf::from(APP)));
    }

    #[test]
    fn from_a_terminal_it_opens_the_installed_app_when_there_is_one() {
        let exe = "/r/target/release/micwm";
        let with_home = env(exe, Some("com.example.term"), Some("/Users/o"));
        let launch = plan(&with_home, |path| path.ends_with("micwm.app"));
        assert_eq!(launch, Launch::Open(PathBuf::from(APP)));
        assert_eq!(plan(&with_home, |_| false), Launch::Here);
        let no_home = env(exe, Some("com.example.term"), None);
        assert_eq!(plan(&no_home, |_| true), Launch::Here);
    }

    #[test]
    fn the_check_is_about_the_app_only_inside_it() {
        let app = Checker::App(PathBuf::from(APP));
        assert_eq!(
            checker(Path::new(EXE_IN_APP), Some(OsStr::new(BUNDLE_ID))),
            app
        );
        assert_eq!(checker(Path::new(EXE_IN_APP), None), app);
        assert_eq!(
            checker(Path::new("/r/micwm"), Some(OsStr::new("com.example.term"))),
            Checker::Host("com.example.term".to_owned())
        );
        assert_eq!(
            checker(Path::new("/r/micwm"), None),
            Checker::Host("this terminal".to_owned())
        );
    }

    #[test]
    fn open_asks_for_a_new_instance_with_the_onboarding_argument() {
        let expected: Vec<OsString> = ["-n", "/A/micwm.app", "--args", "onboarding"]
            .map(OsString::from)
            .to_vec();
        assert_eq!(open_args(Path::new("/A/micwm.app")), expected);
    }
}

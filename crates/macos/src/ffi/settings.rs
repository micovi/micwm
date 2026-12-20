//! What the settings window asks the system: which apps run, where an app is
//! installed and what it is called, the panel to choose an app with, and the sheet
//! to type a name in.

use std::path::{Path, PathBuf};

use block2::RcBlock;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplicationActivationPolicy, NSModalResponse,
    NSModalResponseOK, NSOpenPanel, NSRunningApplication, NSTextField, NSWindow, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSBundle, NSFileManager, NSPoint, NSRect, NSSize, NSString, NSURL,
};

/// Where the panel to choose an app opens.
const APPLICATIONS: &str = "/Applications";
/// The file extension of an app bundle.
const APP_EXTENSION: &str = "app";

/// The button of the name sheet that takes the name; Return presses it.
const ADD: &str = "Add";
/// The button that closes the name sheet; Escape presses it.
const CANCEL: &str = "Cancel";
/// The size of the name sheet's text field.
const NAME_FIELD: (f64, f64) = (228.0, 24.0);

/// An app as the board shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppFace {
    /// The lower-cased bundle ID.
    pub id: String,
    /// The localized name, or the last part of the bundle ID when it is not installed.
    pub name: String,
    /// The app bundle, for its icon.
    pub path: Option<PathBuf>,
}

/// The name to show for an app known only by its bundle ID: the text after the last
/// dot, or the whole ID when nothing follows a dot.
fn last_part(bundle_id: &str) -> &str {
    match bundle_id.rsplit_once('.') {
        Some((_, last)) if !last.is_empty() => last,
        Some(_) | None => bundle_id,
    }
}

/// A file's name as Finder shows it, without the extension of an app bundle.
fn without_extension(display_name: &str) -> &str {
    display_name
        .strip_suffix(".app")
        .filter(|name| !name.is_empty())
        .unwrap_or(display_name)
}

fn file_path(url: &NSURL) -> Option<PathBuf> {
    url.path().map(|path| PathBuf::from(path.to_string()))
}

/// The face of a running app, when it has a bundle ID.
fn running_face(app: &NSRunningApplication) -> Option<AppFace> {
    let id = app.bundleIdentifier()?.to_string().to_lowercase();
    let name = match app.localizedName() {
        Some(name) => name.to_string(),
        None => last_part(&id).to_owned(),
    };
    let path = app.bundleURL().and_then(|url| file_path(&url));
    Some(AppFace { id, name, path })
}

/// The regular apps running now (those with a Dock icon), micwm itself excluded, in
/// launch order.
#[must_use]
pub fn running_apps(_mtm: MainThreadMarker) -> Vec<AppFace> {
    let own = NSRunningApplication::currentApplication().processIdentifier();
    let mut faces = Vec::new();
    for app in NSWorkspace::sharedWorkspace()
        .runningApplications()
        .to_vec()
    {
        if app.activationPolicy() != NSApplicationActivationPolicy::Regular
            || app.processIdentifier() == own
        {
            continue;
        }
        if let Some(face) = running_face(&app) {
            faces.push(face);
        }
    }
    faces
}

/// The face of an installed app by bundle ID; a face without a path when it is not
/// installed.
#[must_use]
pub fn app_face(_mtm: MainThreadMarker, bundle_id: &str) -> AppFace {
    let installed = NSWorkspace::sharedWorkspace()
        .URLForApplicationWithBundleIdentifier(&NSString::from_str(bundle_id))
        .and_then(|url| file_path(&url))
        .and_then(|path| app_at(&path));
    match installed {
        Some(face) => face,
        None => AppFace {
            id: bundle_id.to_lowercase(),
            name: last_part(bundle_id).to_owned(),
            path: None,
        },
    }
}

/// The face of the app bundle at `path`, when it is one with a bundle ID.
#[must_use]
pub fn app_at(path: &Path) -> Option<AppFace> {
    if !path.extension()?.eq_ignore_ascii_case(APP_EXTENSION) {
        return None;
    }
    let location = NSString::from_str(path.to_str()?);
    let bundle = NSBundle::bundleWithURL(&NSURL::fileURLWithPath_isDirectory(&location, true))?;
    let id = bundle.bundleIdentifier()?.to_string().to_lowercase();
    let shown = NSFileManager::defaultManager()
        .displayNameAtPath(&location)
        .to_string();
    Some(AppFace {
        id,
        name: without_extension(&shown).to_owned(),
        path: Some(path.to_path_buf()),
    })
}

/// Shows the file panel on `/Applications`, limited to app bundles, and calls `picked`
/// with the chosen app. Does not block: it is a sheet on `window`.
pub fn pick_app(window: &NSWindow, picked: impl Fn(AppFace) + 'static) {
    let panel = NSOpenPanel::openPanel(window.mtm());
    let start = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(APPLICATIONS), true);
    panel.setDirectoryURL(Some(&start));
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(false);
    panel.setAllowsMultipleSelection(false);
    let kinds = NSArray::from_retained_slice(&[NSString::from_str(APP_EXTENSION)]);
    #[expect(
        deprecated,
        reason = "its replacement takes `UTType`, which needs another crate"
    )]
    panel.setAllowedFileTypes(Some(&kinds));
    let chosen = panel.clone();
    // The panel keeps the block and the block keeps the panel until the sheet ends,
    // when AppKit lets go of the block.
    let done = RcBlock::new(move |response: NSModalResponse| {
        if response != NSModalResponseOK {
            return;
        }
        let face = chosen
            .URL()
            .and_then(|url| file_path(&url))
            .and_then(|path| app_at(&path));
        if let Some(face) = face {
            picked(face);
        }
    });
    panel.beginSheetModalForWindow_completionHandler(window, &done);
}

/// What the sheet that asks for a name shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NameSheet<'a> {
    /// The line in bold.
    pub title: &'a str,
    /// The line under it: what is asked, or why the last name was refused.
    pub detail: &'a str,
    /// What the text field starts with, selected.
    pub typed: &'a str,
}

/// Shows a sheet on `window` with a text field, "Add" and "Cancel", and calls `added`
/// with the field's text when "Add" ends it. Does not block.
pub fn ask_name(window: &NSWindow, sheet: &NameSheet, added: impl Fn(String) + 'static) {
    let mtm = window.mtm();
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(sheet.title));
    alert.setInformativeText(&NSString::from_str(sheet.detail));
    alert.addButtonWithTitle(&NSString::from_str(ADD));
    alert.addButtonWithTitle(&NSString::from_str(CANCEL));
    let field = NSTextField::textFieldWithString(&NSString::from_str(sheet.typed), mtm);
    let size = NSSize::new(NAME_FIELD.0, NAME_FIELD.1);
    field.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), size));
    alert.setAccessoryView(Some(&field));
    // The field takes the keys when the sheet opens, with its text selected.
    alert.window().setInitialFirstResponder(Some(&field));
    let (shown, typed) = (alert.clone(), field);
    // The alert keeps the block and the block keeps the alert until the sheet ends,
    // when AppKit lets go of the block.
    let done = RcBlock::new(move |response: NSModalResponse| {
        let _alive = &shown;
        if response == NSAlertFirstButtonReturn {
            added(typed.stringValue().to_string());
        }
    });
    alert.beginSheetModalForWindow_completionHandler(window, Some(&done));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_an_unknown_app_is_the_end_of_its_bundle_id() {
        assert_eq!(last_part("com.spotify.client"), "client");
        assert_eq!(last_part("Notes"), "Notes");
        assert_eq!(last_part(""), "");
        assert_eq!(last_part("com.example."), "com.example.");
    }

    #[test]
    fn a_display_name_loses_the_app_extension() {
        assert_eq!(without_extension("Calculator.app"), "Calculator");
        assert_eq!(without_extension("Calculator"), "Calculator");
        assert_eq!(without_extension(".app"), ".app");
    }

    #[test]
    fn an_app_bundle_has_a_face() {
        let path = Path::new("/System/Applications/Calculator.app");
        let face = app_at(path).expect("Calculator ships with macOS");
        assert_eq!(face.id, "com.apple.calculator");
        assert!(!face.name.is_empty());
        assert_eq!(Path::new(&face.name).extension(), None);
        assert_eq!(face.path.as_deref(), Some(path));
    }

    #[test]
    fn what_is_not_an_app_has_no_face() {
        assert_eq!(app_at(Path::new("/System/Applications")), None);
        assert_eq!(
            app_at(Path::new("/System/Library/Frameworks/AppKit.framework")),
            None
        );
        assert_eq!(app_at(Path::new("/nowhere/Missing.app")), None);
    }
}

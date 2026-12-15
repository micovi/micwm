//! Where the daemon's socket lives.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The socket path inside a runtime directory: `<dir>/micwm-<uid>.sock`.
#[must_use]
pub fn socket_path_in(dir: &Path, uid: u32) -> PathBuf {
    dir.join(format!("micwm-{uid}.sock"))
}

/// The directory the socket goes in, from what the caller found out:
///
/// 1. `user_temp_dir`, the per-user temporary directory macOS reports through
///    `confstr(_CS_DARWIN_USER_TEMP_DIR)`. It does not depend on the environment, so a
///    daemon started by launchd and a client in a shell agree on it.
/// 2. `tmpdir`, the value of `TMPDIR`, when the system did not answer. In a login
///    shell on macOS this is the same directory.
/// 3. `/tmp` when neither is known or both are empty.
#[must_use]
pub fn runtime_dir(user_temp_dir: Option<PathBuf>, tmpdir: Option<OsString>) -> PathBuf {
    if let Some(dir) = user_temp_dir.filter(|dir| !dir.as_os_str().is_empty()) {
        return dir;
    }
    match tmpdir {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        Some(_) | None => PathBuf::from("/tmp"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_is_named_after_the_user() {
        let path = socket_path_in(Path::new("/var/folders/ab/T/"), 501);
        assert_eq!(path, PathBuf::from("/var/folders/ab/T/micwm-501.sock"));
    }

    #[test]
    fn the_system_s_answer_wins_over_tmpdir() {
        let system = Some(PathBuf::from("/var/folders/ab/T/"));
        assert_eq!(
            runtime_dir(system.clone(), Some(OsString::from("/elsewhere"))),
            PathBuf::from("/var/folders/ab/T/")
        );
        assert_eq!(
            runtime_dir(system, None),
            PathBuf::from("/var/folders/ab/T/")
        );
    }

    #[test]
    fn without_the_system_s_answer_tmpdir_then_tmp() {
        for system in [None, Some(PathBuf::new())] {
            assert_eq!(
                runtime_dir(system.clone(), Some(OsString::from("/x/y"))),
                PathBuf::from("/x/y")
            );
            assert_eq!(
                runtime_dir(system.clone(), Some(OsString::new())),
                PathBuf::from("/tmp")
            );
            assert_eq!(runtime_dir(system, None), PathBuf::from("/tmp"));
        }
    }
}

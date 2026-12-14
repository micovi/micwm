//! Where the daemon's socket lives.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The socket path inside a runtime directory: `<dir>/micwm-<uid>.sock`.
#[must_use]
pub fn socket_path_in(dir: &Path, uid: u32) -> PathBuf {
    dir.join(format!("micwm-{uid}.sock"))
}

/// The socket path for a user: `$TMPDIR/micwm-<uid>.sock`, with `/tmp` when `TMPDIR` is
/// unset or empty. On macOS `TMPDIR` is a per-user directory.
#[must_use]
pub fn socket_path(uid: u32) -> PathBuf {
    socket_path_in(&runtime_dir(std::env::var_os("TMPDIR")), uid)
}

fn runtime_dir(tmpdir: Option<OsString>) -> PathBuf {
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
    fn runtime_dir_falls_back_to_tmp() {
        assert_eq!(
            runtime_dir(Some(OsString::from("/x/y"))),
            PathBuf::from("/x/y")
        );
        assert_eq!(runtime_dir(Some(OsString::new())), PathBuf::from("/tmp"));
        assert_eq!(runtime_dir(None), PathBuf::from("/tmp"));
    }

    #[test]
    fn default_path_ends_with_the_socket_name() {
        assert!(socket_path(501).ends_with("micwm-501.sock"));
    }
}

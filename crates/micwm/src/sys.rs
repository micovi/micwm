//! The libc calls the daemon needs. All `unsafe` code of the crate is in this file.
#![expect(
    unsafe_code,
    reason = "libc has no safe wrappers; each block states why it is sound"
)]

use std::ffi::{CString, OsString};
use std::fs::File;
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering};

/// The real user ID of this process.
#[must_use]
pub fn current_uid() -> u32 {
    // SAFETY: getuid takes no arguments and cannot fail.
    unsafe { libc::getuid() }
}

/// The per-user temporary directory, as `confstr(_CS_DARWIN_USER_TEMP_DIR)` reports
/// it (the system creates it when needed). It is what a login shell has in `TMPDIR`,
/// but unlike `TMPDIR` it does not depend on how the process was started. `None` when
/// the system does not answer.
#[must_use]
pub fn user_temp_dir() -> Option<PathBuf> {
    let mut buffer = vec![0_u8; usize::try_from(libc::PATH_MAX).unwrap_or(1024)];
    // SAFETY: the buffer is writable for its full length, which is the length passed;
    // `confstr` writes at most that many bytes, NUL included.
    let needed = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_TEMP_DIR,
            buffer.as_mut_ptr().cast(),
            buffer.len(),
        )
    };
    // `needed` counts the NUL; 0 is an error, more than the buffer a truncated answer.
    if needed <= 1 || needed > buffer.len() {
        return None;
    }
    buffer.truncate(needed - 1);
    Some(PathBuf::from(OsString::from_vec(buffer)))
}

/// The effective user ID of the process at the other end of a socket.
///
/// # Errors
///
/// The OS error of `getpeereid`.
pub fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
    let mut uid: libc::uid_t = 0;
    let mut gid: libc::gid_t = 0;
    // SAFETY: the descriptor is open for the lifetime of `stream`, and both pointers
    // refer to live locals of the right type.
    let status = unsafe { libc::getpeereid(stream.as_raw_fd(), &raw mut uid, &raw mut gid) };
    if status == 0 {
        Ok(uid)
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Check access without writing a probe file into the installation directory.
pub fn writable_directory(dir: &std::path::Path) -> io::Result<()> {
    let path = std::ffi::CString::new(dir.as_os_str().as_encoded_bytes())?;
    // SAFETY: path is a NUL-terminated string valid for this entire call.
    if unsafe { libc::access(path.as_ptr(), libc::W_OK | libc::X_OK) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Independent, unpredictable operation IDs.
pub fn operation_id() -> u64 {
    let mut id = 0u64;
    // SAFETY: the destination is one writable u64.
    unsafe { libc::arc4random_buf((&raw mut id).cast(), size_of::<u64>()) };
    id
}

/// Exchange the two directory entries without ever unbinding the target name.
pub fn exchange(parent: &File, staging: &File) -> io::Result<()> {
    let name = c"micwm.app".as_ptr();
    // SAFETY: both directories are open for the entire call and name is NUL terminated.
    let result = unsafe {
        libc::renameatx_np(
            parent.as_raw_fd(),
            name,
            staging.as_raw_fd(),
            name,
            libc::RENAME_SWAP,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Kernel-reported peer, independent of the status response.
pub fn peer_pid(stream: &UnixStream) -> io::Result<u32> {
    let mut pid: libc::pid_t = 0;
    let mut len = libc::socklen_t::try_from(size_of_val(&pid)).map_err(io::Error::other)?;
    // SAFETY: pid and len are live and len specifies exactly the space available.
    let rc = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_LOCAL,
            libc::LOCAL_PEERPID,
            (&raw mut pid).cast(),
            &raw mut len,
        )
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    u32::try_from(pid).map_err(io::Error::other)
}

/// Executable for a live pid, if accessible.
pub fn executable(pid: u32) -> Option<PathBuf> {
    let mut path = vec![0u8; 4096];
    let size = u32::try_from(path.len()).ok()?;
    // SAFETY: the output buffer holds size writable bytes.
    let len =
        unsafe { libc::proc_pidpath(i32::try_from(pid).ok()?, path.as_mut_ptr().cast(), size) };
    if len <= 0 {
        return None;
    }
    let end = path.iter().position(|b| *b == 0)?;
    path.truncate(end);
    Some(PathBuf::from(OsString::from_vec(path)))
}

/// Snapshot of the caller's processes for rejecting multi-instance updates.
pub fn user_pids() -> io::Result<Vec<u32>> {
    const PROC_UID_ONLY: u32 = 4;
    let mut pids = vec![0_u32; 65536];
    let bytes = i32::try_from(size_of_val(pids.as_slice())).map_err(io::Error::other)?;
    // SAFETY: the pid array holds exactly bytes writable bytes.
    let n = unsafe {
        libc::proc_listpids(
            PROC_UID_ONLY,
            current_uid(),
            pids.as_mut_ptr().cast(),
            bytes,
        )
    };
    if n <= 0 || n >= bytes {
        return Err(io::Error::other("cannot enumerate micwm instances"));
    }
    pids.truncate(usize::try_from(n).map_err(io::Error::other)? / size_of::<u32>());
    Ok(pids)
}

/// The parent of a process, or `None` when the process does not exist or cannot be
/// read.
#[must_use]
pub fn parent_pid(pid: i32) -> Option<i32> {
    let mut info = MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    let size = libc::c_int::try_from(size_of::<libc::proc_bsdinfo>()).ok()?;
    // SAFETY: the buffer is a writable `proc_bsdinfo` and `size` is its exact size, which
    // is what PROC_PIDTBSDINFO fills in.
    let written = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    if written != size {
        return None;
    }
    // SAFETY: the kernel filled the whole struct, and it was zeroed before, which is a
    // valid value for this plain-data struct.
    let info = unsafe { info.assume_init() };
    i32::try_from(info.pbi_ppid).ok()
}

/// Whether the other end of a socket has closed it. Does not block and consumes nothing.
#[must_use]
pub fn peer_closed(stream: &UnixStream) -> bool {
    let mut byte = 0_u8;
    // SAFETY: the descriptor is open for the lifetime of `stream`, and the buffer is one
    // writable byte, matching the length passed.
    let read = unsafe {
        libc::recv(
            stream.as_raw_fd(),
            (&raw mut byte).cast(),
            1,
            libc::MSG_PEEK | libc::MSG_DONTWAIT,
        )
    };
    if read > 0 {
        return false;
    }
    if read == 0 {
        return true;
    }
    let kind = io::Error::last_os_error().kind();
    kind != io::ErrorKind::WouldBlock && kind != io::ErrorKind::Interrupted
}

/// The write end of the self-pipe, or -1 before [`signal_pipe`] ran.
static SIGNAL_PIPE: AtomicI32 = AtomicI32::new(-1);

/// The signal handler. It only loads an atomic and calls `write`, both of which are
/// async-signal-safe, and it leaves `errno` as it found it.
extern "C" fn on_signal(_signal: libc::c_int) {
    let fd = SIGNAL_PIPE.load(Ordering::Relaxed);
    if fd < 0 {
        return;
    }
    let byte = 1_u8;
    // SAFETY: `__error` returns the thread's errno location, which is always valid.
    // `write` gets a live one-byte buffer; the pipe is non-blocking, so it cannot hang,
    // and a full pipe already holds a pending wake-up.
    unsafe {
        let errno = libc::__error();
        let saved = *errno;
        libc::write(fd, (&raw const byte).cast(), 1);
        *errno = saved;
    }
}

/// Installs a handler for `signals` that writes one byte to a pipe per signal, and
/// returns the read end. Reading from it blocks until a signal arrives.
///
/// The handler is process-wide: a later call redirects the signals of earlier calls to
/// the new pipe.
///
/// # Errors
///
/// The OS error of `pipe`, `fcntl`, or `sigaction`.
pub fn signal_pipe(signals: &[libc::c_int]) -> io::Result<File> {
    let mut fds = [0 as libc::c_int; 2];
    // SAFETY: `fds` is a writable array of two descriptors, as `pipe` requires.
    if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let [read_fd, write_fd] = fds;
    // SAFETY: `read_fd` was just returned by `pipe` and nothing else owns it.
    let reader = unsafe { File::from_raw_fd(read_fd) };
    for fd in [read_fd, write_fd] {
        // SAFETY: both descriptors are open; F_SETFD with FD_CLOEXEC takes an int.
        if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    // SAFETY: `write_fd` is open; F_SETFL with O_NONBLOCK takes an int.
    if unsafe { libc::fcntl(write_fd, libc::F_SETFL, libc::O_NONBLOCK) } != 0 {
        return Err(io::Error::last_os_error());
    }
    SIGNAL_PIPE.store(write_fd, Ordering::Relaxed);
    for signal in signals {
        install(*signal)?;
    }
    Ok(reader)
}

fn install(signal: libc::c_int) -> io::Result<()> {
    // SAFETY: a zeroed `sigaction` is a valid value; the fields that matter are set
    // below before the struct is passed on.
    let mut action: libc::sigaction = unsafe { MaybeUninit::zeroed().assume_init() };
    let handler: extern "C" fn(libc::c_int) = on_signal;
    action.sa_sigaction = handler as libc::sighandler_t;
    action.sa_flags = libc::SA_RESTART;
    // SAFETY: `action.sa_mask` is a live signal set, and `action` is fully initialized
    // for `sigaction`; a null old-action pointer is allowed.
    let status = unsafe {
        libc::sigemptyset(&raw mut action.sa_mask);
        libc::sigaction(signal, &raw const action, std::ptr::null_mut())
    };
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// The second of the day in the local time zone for a Unix time, 0 when the system
/// cannot say.
#[must_use]
pub fn local_seconds_of_day(unix_seconds: u64) -> u32 {
    let Ok(time) = libc::time_t::try_from(unix_seconds) else {
        return 0;
    };
    let mut parts = MaybeUninit::<libc::tm>::zeroed();
    // SAFETY: `time` and `parts` are live for the call, and `localtime_r` writes only
    // into `parts`. It is the thread-safe variant of `localtime`.
    let filled = unsafe { libc::localtime_r(&raw const time, parts.as_mut_ptr()) };
    if filled.is_null() {
        return 0;
    }
    // SAFETY: `localtime_r` returned non-null, so it initialized `parts`.
    let parts = unsafe { parts.assume_init() };
    let seconds = parts.tm_hour * 3600 + parts.tm_min * 60 + parts.tm_sec;
    u32::try_from(seconds).unwrap_or(0)
}

/// Whether this process may create files in the directory `dir`, by its permissions and
/// ACLs. `false` also when the path has a NUL byte or does not exist.
#[must_use]
pub fn writable(dir: &Path) -> bool {
    let Ok(path) = CString::new(dir.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: `path` is a NUL-terminated string that lives for the call; `access` only
    // reads it.
    unsafe { libc::access(path.as_ptr(), libc::W_OK) == 0 }
}

/// Sends a signal to this process. For tests of the signal path.
#[cfg(test)]
pub fn raise(signal: libc::c_int) {
    // SAFETY: `raise` accepts any signal number and reports bad ones as an error.
    unsafe {
        libc::raise(signal);
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    #[test]
    fn the_local_second_of_the_day_is_within_a_day_and_follows_the_clock() {
        let now = 1_797_206_400;
        let first = local_seconds_of_day(now);
        assert!(first < 86_400 + 2, "{first}");
        let next = local_seconds_of_day(now + 1);
        assert!(next == first + 1 || next == 0, "{first} then {next}");
    }

    #[test]
    fn a_temp_dir_is_writable_and_a_missing_or_odd_path_is_not() {
        let dir = crate::testing::TempDir::new();
        assert!(writable(dir.path()));
        assert!(!writable(&dir.path().join("missing")));
        assert!(!writable(Path::new("/System")));
        assert!(!writable(Path::new("a\0b")));
    }

    #[test]
    fn the_user_temp_dir_is_an_existing_absolute_directory() {
        let dir = user_temp_dir().unwrap();
        assert!(dir.is_absolute(), "{}", dir.display());
        assert!(dir.is_dir(), "{}", dir.display());
    }

    #[test]
    fn uid_of_a_socket_pair_is_our_own() {
        let (a, _b) = UnixStream::pair().unwrap();
        assert_eq!(peer_uid(&a).unwrap(), current_uid());
    }

    #[test]
    fn parent_of_this_process_is_known_and_a_missing_pid_is_not() {
        let own = i32::try_from(std::process::id()).unwrap();
        let parent = parent_pid(own).unwrap();
        assert_eq!(
            parent,
            i32::try_from(std::os::unix::process::parent_id()).unwrap()
        );
        assert_eq!(parent_pid(-5), None);
    }

    #[test]
    fn peer_closed_sees_a_hangup_and_not_an_idle_or_talking_peer() {
        let (a, b) = UnixStream::pair().unwrap();
        assert!(!peer_closed(&a));
        std::io::Write::write_all(&mut &b, b"x").unwrap();
        assert!(!peer_closed(&a));
        let mut byte = [0_u8; 1];
        (&a).read_exact(&mut byte).unwrap();
        drop(b);
        assert!(peer_closed(&a));
    }
}

#[cfg(test)]
mod update_tests {
    use super::*;
    #[test]
    fn update_peer_is_reported_by_the_kernel() -> anyhow::Result<()> {
        let (client, _peer) = UnixStream::pair()?;
        let pid = std::process::id();
        anyhow::ensure!(peer_pid(&client)? == pid);
        anyhow::ensure!(user_pids()?.contains(&pid));
        anyhow::ensure!(executable(pid) == Some(std::env::current_exe()?.canonicalize()?));
        Ok(())
    }
}

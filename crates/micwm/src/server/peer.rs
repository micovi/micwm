//! Who may talk to the daemon: only processes of the user who runs it.

use std::fmt;
use std::os::unix::net::UnixStream;

use crate::sys;

/// A connection from another user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ForeignPeer {
    /// The user at the other end.
    pub peer: u32,
    /// The user who runs the daemon.
    pub owner: u32,
}

impl fmt::Display for ForeignPeer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "connection from uid {} refused; the daemon belongs to uid {}",
            self.peer, self.owner
        )
    }
}

impl std::error::Error for ForeignPeer {}

/// Accepts a peer only when it runs as the daemon's own user. Root gets no exception.
///
/// # Errors
///
/// [`ForeignPeer`] for any other user.
pub const fn check_peer(peer: u32, owner: u32) -> Result<(), ForeignPeer> {
    if peer == owner {
        Ok(())
    } else {
        Err(ForeignPeer { peer, owner })
    }
}

/// Checks the user at the other end of a connection with `getpeereid`.
///
/// # Errors
///
/// When the peer cannot be identified or is another user.
pub fn check_stream(stream: &UnixStream, owner: u32) -> anyhow::Result<()> {
    let peer = sys::peer_uid(stream)?;
    check_peer(peer, owner)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_owner_is_accepted() {
        assert_eq!(check_peer(501, 501), Ok(()));
    }

    #[test]
    fn another_user_and_root_are_refused() {
        assert_eq!(
            check_peer(502, 501),
            Err(ForeignPeer {
                peer: 502,
                owner: 501
            })
        );
        let root = check_peer(0, 501).unwrap_err();
        assert_eq!(
            root.to_string(),
            "connection from uid 0 refused; the daemon belongs to uid 501"
        );
    }

    #[test]
    fn a_real_connection_is_checked_against_the_given_owner() {
        let (a, _b) = UnixStream::pair().unwrap();
        let own = sys::current_uid();
        check_stream(&a, own).unwrap();
        let error = check_stream(&a, own.wrapping_add(1)).unwrap_err();
        assert!(error.to_string().contains("refused"), "{error}");
    }
}

//! Who is asking, and in which login.
use std::os::unix::net::UnixStream;

/// Whether the other end of a socket is a program of the same user.
pub fn same(stream: &UnixStream) -> bool {
    let own = nix::unistd::getuid();
    #[cfg(target_os = "linux")]
    let peer = {
        use nix::sys::socket::{getsockopt, sockopt::PeerCredentials};
        getsockopt(stream, PeerCredentials).map(|c| nix::unistd::Uid::from_raw(c.uid()))
    };
    #[cfg(target_os = "macos")]
    let peer = nix::unistd::getpeereid(stream).map(|p| p.0);
    peer.is_ok_and(|p| p == own)
}
/// A name for this login: what is trusted ends with it. macOS has none that a program
/// without a window could read, so there it lasts until the next start of the computer.
pub fn session() -> Option<String> {
    #[cfg(target_os = "linux")]
    return std::env::var("XDG_SESSION_ID").ok().filter(|s| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    });
    #[cfg(target_os = "macos")]
    {
        use nix::libc;
        let mut at = libc::timeval {
            tv_sec: 0,
            tv_usec: 0,
        };
        let mut size = std::mem::size_of::<libc::timeval>();
        // SAFETY: the name ends with a zero, and the place is as large as its size says.
        let done = unsafe {
            libc::sysctlbyname(
                c"kern.boottime".as_ptr(),
                (&raw mut at).cast(),
                &mut size,
                std::ptr::null_mut(),
                0,
            )
        };
        (done == 0 && at.tv_sec > 0).then(|| format!("boot-{}", at.tv_sec))
    }
}
/// What to put before a command that needs root. The system asks for the password.
pub fn root() -> Vec<&'static str> {
    if cfg!(target_os = "macos") {
        vec![
            "/usr/bin/osascript",
            "-e",
            "on run argv",
            "-e",
            "set all to \"\"",
            "-e",
            "repeat with word in argv",
            "-e",
            "set all to all & quoted form of word & \" \"",
            "-e",
            "end repeat",
            "-e",
            "do shell script all with administrator privileges without altering line endings",
            "-e",
            "end run",
            "--",
        ]
    } else {
        vec!["pkexec"]
    }
}

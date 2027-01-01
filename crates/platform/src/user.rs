//! Who is asking, and in which login.
use std::{
    io::Read,
    os::unix::net::UnixStream,
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};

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
/// The `PATH` of a terminal, for a program that was not started from one. A Mac gives its programs a short one, and then
/// nothing is found that was installed by the user. Nothing when ours is the right one already. This can take seconds.
pub fn path() -> Option<String> {
    let from_terminal = std::env::var_os("TERM").is_some();
    if cfg!(not(target_os = "macos")) || from_terminal {
        return None;
    }
    let shell = std::env::var("SHELL").unwrap_or("/bin/zsh".into());
    path_of(&shell, Duration::from_secs(5))
}
/// What a login shell makes of it. A shell that asks something or never ends is not waited for.
fn path_of(shell: &str, wait: Duration) -> Option<String> {
    let mut child = Command::new(shell)
        .args(["-ilc", "/usr/bin/env"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut all = vec![];
        let _ = out.read_to_end(&mut all);
        let _ = tx.send(all);
    });
    let all = rx.recv_timeout(wait);
    let _ = child.kill();
    let _ = child.wait();
    // it may greet before
    String::from_utf8_lossy(&all.ok()?)
        .lines()
        .rev()
        .find_map(|l| l.strip_prefix("PATH="))
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
}
/// The shell the user has chosen.
pub fn shell() -> String {
    std::env::var("SHELL")
        .ok()
        .filter(|s| s.starts_with('/'))
        .or_else(|| {
            let own = nix::unistd::User::from_uid(nix::unistd::getuid()).ok()??;
            Some(own.shell.to_str()?.to_owned())
        })
        .filter(|s| std::path::Path::new(s).exists())
        .unwrap_or("/bin/sh".into())
}
/// Where a program of the user stands now.
pub fn folder(pid: u32) -> Option<std::path::PathBuf> {
    #[cfg(target_os = "linux")]
    return std::fs::read_link(format!("/proc/{pid}/cwd")).ok();
    #[cfg(target_os = "macos")]
    {
        use nix::libc;
        let mut all: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of::<libc::proc_vnodepathinfo>() as i32;
        // SAFETY: the place is as large as its size says, and nothing but zeros is a right value of it too.
        let got = unsafe {
            libc::proc_pidinfo(
                pid as i32,
                libc::PROC_PIDVNODEPATHINFO,
                0,
                (&raw mut all).cast(),
                size,
            )
        };
        if got != size {
            return None;
        }
        let path = all.pvi_cdir.vip_path.as_ptr().cast::<std::ffi::c_char>();
        // SAFETY: the system ends it with a zero.
        let path = unsafe { std::ffi::CStr::from_ptr(path) };
        use std::os::unix::ffi::OsStrExt;
        (!path.is_empty()).then(|| std::ffi::OsStr::from_bytes(path.to_bytes()).into())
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt, time::Instant};

    #[test]
    fn a_shell_tells_its_path() {
        let dir = tempfile::tempdir().unwrap();
        let shell = |text: &str| {
            // `cp` makes the file that runs. If we had it open for writing, a test beside this one that starts a
            // program could pass it on for a moment, and "text file busy" would be all we get.
            let (from, at) = (dir.path().join("text"), dir.path().join("shell"));
            fs::write(&from, format!("#!/bin/sh\n{text}\n")).unwrap();
            fs::set_permissions(&from, fs::Permissions::from_mode(0o755)).unwrap();
            fs::remove_file(&at).ok();
            let made = Command::new("cp").args([&from, &at]).status().unwrap();
            assert!(made.success());
            at.to_str().unwrap().to_owned()
        };
        let long = Duration::from_secs(5);
        let greets = shell("echo hello; echo PATH=/old; PATH=/opt/bin:/bin exec \"$2\"");
        assert_eq!(path_of(&greets, long).as_deref(), Some("/opt/bin:/bin"));
        assert_eq!(path_of(&shell("exit 1"), long), None);
        assert_eq!(path_of("/nowhere/shell", long), None);
        let at = Instant::now();
        assert_eq!(
            path_of(&shell("exec sleep 20"), Duration::from_millis(100)),
            None
        );
        assert!(at.elapsed() < Duration::from_secs(3));
    }
}

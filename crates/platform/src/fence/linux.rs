//! bubblewrap, and Landlock for the sockets it cannot see.
use super::{KITS, Walls};
use std::{
    ffi::{OsStr, OsString},
    io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::OnceLock,
};

const SYSTEM: [&str; 14] = [
    "/usr",
    "/bin",
    "/sbin",
    "/lib",
    "/lib32",
    "/lib64",
    "/etc",
    "/opt",
    "/nix",
    "/gnu",
    "/run/current-system",
    "/var/lib/pacman",
    "/var/lib/dpkg",
    "/var/lib/rpm",
];
/// No way back: no new privileges, no second user namespace, nothing left running behind.
const BASE: [&str; 8] = [
    "--unshare-user",
    "--disable-userns",
    "--unshare-pid",
    "--unshare-ipc",
    "--unshare-uts",
    "--unshare-cgroup-try",
    "--die-with-parent",
    "--clearenv",
];
fn program() -> Option<&'static Path> {
    static AT: OnceLock<Option<PathBuf>> = OnceLock::new();
    AT.get_or_init(|| crate::which("bwrap")).as_deref()
}
pub(super) fn missing() -> Option<&'static str> {
    let Some(bwrap) = program() else {
        return Some("bubblewrap is not installed");
    };
    let works = Command::new(bwrap)
        .args(BASE)
        .args(["--ro-bind", "/", "/", "--proc", "/proc", "--dev", "/dev"])
        .args(["/usr/bin/env", "true"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|c| c.success());
    (!works).then_some("this system does not allow it: user namespaces are off")
}
#[derive(Default)]
struct Plan(Vec<OsString>);
impl Plan {
    fn add(&mut self, words: &[&dyn AsRef<OsStr>]) {
        self.0.extend(words.iter().map(|w| w.as_ref().to_owned()))
    }
    fn same(&mut self, how: &str, path: &Path) {
        self.add(&[&how, &path, &path])
    }
}
pub(super) fn argv(w: &Walls) -> io::Result<Vec<OsString>> {
    let mut p = Plan::default();
    p.add(&[&program().ok_or(io::ErrorKind::NotFound)?]);
    p.0.extend(BASE.map(Into::into));
    if !w.tty {
        p.add(&[&"--new-session"])
    }
    if !w.net {
        p.add(&[&"--unshare-net"])
    }
    for at in SYSTEM {
        p.same("--ro-bind-try", Path::new(at))
    }
    for words in [
        ["--proc", "/proc"],
        ["--dev", "/dev"],
        ["--tmpfs", "/tmp"],
        ["--dir", "/var/tmp"],
    ] {
        p.add(&[&words[0], &words[1]])
    }
    // Names of the network are often kept in a folder that is not here.
    if let Ok(names) = Path::new("/etc/resolv.conf").canonicalize()
        && !names.starts_with("/etc")
    {
        p.same("--ro-bind", &names)
    }
    p.add(&[&"--bind", &w.own, &w.home]);
    for at in KITS {
        p.same("--ro-bind-try", &w.home.join(at))
    }
    for at in &w.notes {
        p.same("--ro-bind", at)
    }
    for (at, write) in &w.also {
        p.same(
            if *write {
                "--bind-try"
            } else {
                "--ro-bind-try"
            },
            at,
        )
    }
    p.same("--bind", &w.root);
    // A mount cannot be moved away and made anew.
    for at in &w.git {
        p.same("--ro-bind", at)
    }
    for sub in &w.modules {
        for up in sub.ancestors().take_while(|u| **u != w.root) {
            p.same("--bind", up)
        }
        p.same("--ro-bind", &sub.join(".git"))
    }
    for at in &w.hide {
        p.add(&[&"--tmpfs", at])
    }
    p.add(&[&"--chdir", &w.root]);
    for (k, v) in &w.env {
        p.add(&[&"--setenv", k, v])
    }
    if w.tty {
        p.add(&[&"/usr/bin/env", &"--default-signal=INT,QUIT,TSTP"])
    }
    Ok(p.0)
}
/// Sockets without a file go through every mount, and the X server has one: with it a command
/// could read the clipboard and press keys. The kernel shuts them, from 6.12 on.
#[cfg(target_os = "linux")]
pub(super) fn shut() -> io::Result<()> {
    use nix::libc::{
        PR_SET_NO_NEW_PRIVS, SYS_landlock_create_ruleset, SYS_landlock_restrict_self, close, prctl,
        syscall,
    };
    #[repr(C)]
    struct Rules {
        files: u64,
        net: u64,
        scoped: u64,
    }
    const VERSION: u32 = 1;
    const ABSTRACT: u64 = 1;
    let rules = Rules {
        files: 0,
        net: 0,
        scoped: ABSTRACT,
    };
    // SAFETY: plain system calls with a struct that lives longer than they do.
    unsafe {
        let none = std::ptr::null::<Rules>();
        if syscall(SYS_landlock_create_ruleset, none, 0usize, VERSION) < 6 {
            return Ok(());
        }
        let size = std::mem::size_of::<Rules>();
        let fd = syscall(SYS_landlock_create_ruleset, &raw const rules, size, 0u32);
        if fd < 0
            || prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0
            || syscall(SYS_landlock_restrict_self, fd, 0u32) != 0
        {
            return Err(io::Error::last_os_error());
        }
        close(fd as i32);
    }
    Ok(())
}

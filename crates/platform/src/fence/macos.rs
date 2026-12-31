//! Seatbelt through `sandbox-exec`. It cannot put another folder in the place of the home,
//! so the command gets a `HOME` of its own, and the tools are told where they really are.
use super::{KITS, Walls};
use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const PROGRAM: &str = "/usr/bin/sandbox-exec";
/// The last rule that fits wins. Paths come as parameters: none of them is written into this text.
const BASE: &str = r#"(version 1)
(deny default)
(allow process-exec process-fork)
(allow signal process-info* (target same-sandbox))
(allow sysctl-read)
(allow pseudo-tty)
(allow ipc-posix-sem ipc-posix-shm*)
(allow file-read-metadata)
(allow file-read* (literal "/")
  (subpath "/usr") (subpath "/bin") (subpath "/sbin") (subpath "/opt") (subpath "/nix")
  (subpath "/System") (subpath "/Library") (subpath "/Applications/Xcode.app")
  (subpath "/private/etc") (subpath "/private/var/db") (subpath "/private/var/select") (subpath "/dev"))
(allow file-write* file-ioctl
  (literal "/dev/null") (literal "/dev/zero") (literal "/dev/tty") (literal "/dev/ptmx")
  (literal "/dev/dtracehelper") (regex #"^/dev/ttys[0-9]+$") (regex #"^/dev/fd/"))
(allow mach-lookup
  (global-name "com.apple.system.opendirectoryd.libinfo") (global-name "com.apple.system.opendirectoryd.membership")
  (global-name "com.apple.system.logger") (global-name "com.apple.system.notification_center")
  (global-name "com.apple.bsd.dirhelper"))
"#;
/// Internet, names and certificates. No sockets of files: docker and the ssh agent have some.
const NET: &str = r#"(allow system-socket)
(allow network-outbound (remote ip) (literal "/private/var/run/mDNSResponder"))
(allow network-inbound network-bind (local ip))
(allow mach-lookup
  (global-name "com.apple.SystemConfiguration.configd") (global-name "com.apple.SystemConfiguration.DNSConfiguration")
  (global-name "com.apple.trustd") (global-name "com.apple.trustd.agent") (global-name "com.apple.networkd"))
"#;
/// Tools that look for themselves in the home folder, and the names that tell them where it was.
const PLACES: [(&str, &str); 8] = [
    ("RUSTUP_HOME", ".rustup"),
    ("NVM_DIR", ".nvm"),
    ("VOLTA_HOME", ".volta"),
    ("PYENV_ROOT", ".pyenv"),
    ("ASDF_DATA_DIR", ".asdf"),
    ("SDKMAN_DIR", ".sdkman"),
    ("DOTNET_ROOT", ".dotnet"),
    ("OPAMROOT", ".opam"),
];

/// The tools behind `/usr/bin/git`, `make` and others. What lies there only looks for them, and that takes a second
/// and leaves complaints when it can not write down what it has found.
fn developer() -> Option<PathBuf> {
    [
        std::env::var_os("DEVELOPER_DIR").map(PathBuf::from),
        std::fs::read_link("/var/db/xcode_select_link").ok(),
        Some("/Applications/Xcode.app/Contents/Developer".into()),
        Some("/Library/Developer/CommandLineTools".into()),
    ]
    .into_iter()
    .flatten()
    .filter_map(|at| at.canonicalize().ok())
    .find(|at| at.join("usr/bin/git").is_file())
}
/// The real tools come just before the ones that look for them. What the user has put first stays first.
fn with_tools(path: &OsStr, tools: &Path) -> OsString {
    let mut all: Vec<_> = std::env::split_paths(path).collect();
    let at = all.iter().position(|p| p == Path::new("/usr/bin"));
    all.insert(at.unwrap_or(all.len()), tools.join("usr/bin"));
    std::env::join_paths(all).unwrap_or(path.into())
}
/// Where those that look for a tool have written down what they have found before: `cc` and `clang` need it. It is
/// only read. Whoever could write there would choose what `git` is outside of the walls.
fn found() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        use nix::libc;
        use std::os::unix::ffi::OsStrExt;
        let mut at = [0u8; 1024];
        // SAFETY: the place is as large as its size says. The answer counts the zero at the end.
        let long = unsafe {
            libc::confstr(
                libc::_CS_DARWIN_USER_TEMP_DIR,
                at.as_mut_ptr().cast(),
                at.len(),
            )
        };
        let dir = at.get(..long.checked_sub(1)?)?;
        Path::new(OsStr::from_bytes(dir))
            .canonicalize()
            .ok()
            .map(|dir| dir.join("xcrun_db"))
    }
    #[cfg(not(target_os = "macos"))]
    None
}
pub(super) fn missing() -> Option<&'static str> {
    if !Path::new(PROGRAM).exists() {
        return Some("this system has no sandbox-exec");
    }
    let works = Command::new(PROGRAM)
        .args(["-p", "(version 1)(allow default)", "/usr/bin/true"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|c| c.success());
    (!works).then_some("this system does not allow it: sandbox-exec has failed")
}
#[derive(Default)]
struct Profile {
    text: String,
    paths: Vec<PathBuf>,
}
impl Profile {
    fn rule(&mut self, what: &str, how: &str, path: &Path) {
        let n = self.paths.len();
        self.text += &format!("({what} ({how} (param \"P{n}\")))\n");
        self.paths.push(path.into());
    }
}
pub(super) fn argv(w: &Walls) -> Vec<OsString> {
    let mut p = Profile {
        text: BASE.into(),
        ..Default::default()
    };
    if w.net {
        p.text += NET
    }
    for at in KITS {
        p.rule("allow file-read*", "subpath", &w.home.join(at))
    }
    for at in &w.notes {
        p.rule("allow file-read*", "literal", at)
    }
    if let Some(at) = found() {
        p.rule("allow file-read*", "literal", &at)
    }
    let tools = developer();
    if let Some(at) = &tools {
        p.rule("allow file-read*", "subpath", at)
    }
    for (at, write) in &w.also {
        p.rule(
            if *write {
                "allow file-read* file-write*"
            } else {
                "allow file-read*"
            },
            "subpath",
            at,
        )
    }
    for at in [&w.own, &w.root] {
        p.rule("allow file-read* file-write* network*", "subpath", at)
    }
    for at in &w.git {
        // The folder of a worktree lies elsewhere and is read as well.
        p.rule("allow file-read*", "subpath", at);
        p.rule("deny file-write*", "subpath", at)
    }
    for sub in &w.modules {
        p.rule("deny file-write*", "subpath", &sub.join(".git"));
        // Nor can the folder around it be moved away and made anew.
        for up in sub.ancestors().take_while(|u| **u != w.root) {
            p.rule("deny file-write-unlink", "literal", up)
        }
    }
    for at in &w.hide {
        p.rule("deny file-read* file-write*", "subpath", at)
    }
    let mut out: Vec<OsString> = vec![PROGRAM.into(), "-p".into(), p.text.into()];
    for (n, path) in p.paths.iter().enumerate() {
        let mut word = OsString::from(format!("P{n}="));
        word.push(path);
        out.extend(["-D".into(), word])
    }
    out.extend(["/usr/bin/env".into(), "-i".into()]);
    let mut set = |k: &str, v: &Path| {
        let mut word = OsString::from(format!("{k}="));
        word.push(v);
        out.push(word)
    };
    set("HOME", &w.own);
    set("TMPDIR", &w.own.join("tmp"));
    let has = |k: &str| w.env.iter().any(|(name, _)| name == k);
    for (k, at) in PLACES {
        let at = w.home.join(at);
        if !has(k) && at.is_dir() {
            set(k, &at)
        }
    }
    if let Some(at) = w.notes.iter().find(|n| n.ends_with(".gitconfig")) {
        set("GIT_CONFIG_GLOBAL", at)
    }
    for (k, v) in w.env.iter().filter(|(k, _)| k != "HOME") {
        let mut word = k.clone();
        word.push("=");
        match &tools {
            Some(at) if k == "PATH" => word.push(with_tools(v, at)),
            _ => word.push(v),
        }
        out.push(word)
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_tools_come_before_those_that_look_for_them() {
        let path = |from: &str| with_tools(OsStr::new(from), Path::new("/x"));
        assert_eq!(path("/own:/usr/bin:/bin"), "/own:/x/usr/bin:/usr/bin:/bin");
        assert_eq!(path("/own"), "/own:/x/usr/bin");
    }
    #[test]
    fn paths_are_parameters_and_the_last_rules_shut() {
        let w = Walls {
            root: "/w/a \"b\")(allow default".into(),
            home: "/Users/u".into(),
            own: "/r".into(),
            git: vec!["/w/.git".into()],
            hide: vec!["/keys".into()],
            env: vec![
                ("PATH".into(), "/bin".into()),
                ("HOME".into(), "/Users/u".into()),
            ],
            ..Default::default()
        };
        let argv = argv(&w);
        let text = argv[2].to_str().unwrap();
        assert!(
            !text.contains("allow default") && !text.contains("/Users"),
            "{text}"
        );
        assert!(!text.contains("remote ip"), "no network unless it is open");
        let last = text.trim().lines().last().unwrap();
        assert!(
            last.starts_with("(deny file-read* file-write* (subpath (param"),
            "{last}"
        );
        assert_eq!(text.matches('(').count(), text.matches(')').count());
        let words: Vec<_> = argv.iter().map(|a| a.to_str().unwrap()).collect();
        assert!(words.contains(&"HOME=/r") && !words.contains(&"HOME=/Users/u"));
        assert!(words.iter().any(|w| w.ends_with("=/keys")));
    }
}

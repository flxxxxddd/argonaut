//! The engine as a service of the login: it goes on without a window, and answers that take long are not lost with one.
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use crate::dirs::Dirs;

const UNIT: &str = "argonaut.service";
const LABEL: &str = "cloud.cyka.argonaut.engine";
/// One that holds the chats has to let go of them first, and then it is tried again.
const COMES: Duration = Duration::from_secs(12);

/// Where the system reads about it.
fn file() -> Option<PathBuf> {
    let home = PathBuf::from(env::var_os("HOME")?);
    if cfg!(target_os = "macos") {
        return Some(home.join(format!("Library/LaunchAgents/{LABEL}.plist")));
    }
    let config = env::var_os("XDG_CONFIG_HOME").filter(|c| !c.is_empty());
    let config = config.map_or(home.join(".config"), PathBuf::from);
    Some(config.join("systemd/user").join(UNIT))
}
/// Whether we have set it up. A desktop shell may have one of its own for the same chats, that one is not ours.
pub fn here() -> bool {
    file().is_some_and(|f| f.exists())
}
/// Whether there is something that could run it.
pub fn can() -> bool {
    cfg!(target_os = "macos") || Path::new("/run/systemd/system").exists()
}
/// Sets it up and waits until it listens. `path` is the `PATH` of its commands, when that of the login will not do.
pub fn on(engine: &Path, path: Option<&str>) -> Result<(), String> {
    let file = file().ok_or("there is no home folder")?;
    let text = if cfg!(target_os = "macos") {
        plist(engine, path)
    } else {
        unit(engine, path)
    };
    keep(&file, &text).map_err(|e| e.to_string())?;
    let done = if cfg!(target_os = "macos") {
        let _ = tell(&["launchctl", "bootout", &place(true)]);
        // the one before it may still be on its way out, and until then there is no room for another
        let (end, at) = (Instant::now() + COMES, place(false));
        loop {
            match tell(&["launchctl", "bootstrap", &at, &file.to_string_lossy()]) {
                Err(_) if Instant::now() < end => thread::sleep(Duration::from_millis(200)),
                done => break done,
            }
        }
    } else {
        tell(&["systemctl", "--user", "daemon-reload"])
            .and_then(|_| tell(&["systemctl", "--user", "enable", "--now", UNIT]))
    };
    done.and_then(|_| listens()).inspect_err(|_| {
        // a service that does not work must not be there the next time either
        let _ = off();
    })
}
pub fn off() -> Result<(), String> {
    let file = file().ok_or("there is no home folder")?;
    let done = if cfg!(target_os = "macos") {
        tell(&["launchctl", "bootout", &place(true)])
    } else {
        tell(&["systemctl", "--user", "disable", "--now", UNIT])
    };
    match fs::remove_file(&file) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.to_string()),
        _ => {}
    }
    if cfg!(not(target_os = "macos")) {
        let _ = tell(&["systemctl", "--user", "daemon-reload"]);
    }
    done
}
/// Starts it anew, because there is a newer one.
pub fn again() -> Result<(), String> {
    if cfg!(target_os = "macos") {
        tell(&["launchctl", "kickstart", "-k", &place(true)])?
    } else {
        tell(&["systemctl", "--user", "restart", UNIT])?
    }
    listens()
}

/// The login of this user, or our service in it.
fn place(whole: bool) -> String {
    let login = format!("gui/{}", nix::unistd::getuid());
    match whole {
        true => format!("{login}/{LABEL}"),
        false => login,
    }
}
fn listens() -> Result<(), String> {
    let at = Dirs::discover().ok().and_then(|d| d.socket());
    let at = at.ok_or("there is no folder for its socket")?;
    let end = Instant::now() + COMES;
    while std::os::unix::net::UnixStream::connect(&at).is_err() {
        if Instant::now() > end {
            return Err("the service was started, and does not answer".into());
        }
        thread::sleep(Duration::from_millis(50))
    }
    Ok(())
}
fn tell(words: &[&str]) -> Result<(), String> {
    let out = Command::new(words[0])
        .args(&words[1..])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{}: {e}", words[0]))?;
    if out.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&out.stderr);
    let why = why.lines().find(|l| !l.trim().is_empty());
    Err(why.unwrap_or("the system did not say why").trim().into())
}
fn keep(at: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = at.parent() {
        fs::create_dir_all(dir)?
    }
    let new = at.with_extension("new");
    fs::write(&new, text)?;
    fs::rename(&new, at)
}

/// It ends with the session, like the windows it works for.
fn unit(engine: &Path, path: Option<&str>) -> String {
    // a `$` means nothing in these two lines
    let word = |w: &str| {
        let w = w.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{}\"", w.replace('%', "%%"))
    };
    let engine = word(&engine.to_string_lossy());
    let path = path.map_or(String::new(), |p| {
        format!("Environment={}\n", word(&format!("PATH={p}")))
    });
    format!(
        "# Written by Argonaut. Its switch is in the settings of the window.
[Unit]
Description=Argonaut, an agent that asks before it acts
PartOf=graphical-session.target
After=graphical-session.target
StartLimitIntervalSec=60
StartLimitBurst=8

[Service]
ExecStart={engine} daemon
Environment=ARGONAUT_CONTEXT=1
{path}Restart=on-failure
RestartSec=1
UMask=0077
KillMode=control-group
TimeoutStopSec=10

[Install]
WantedBy=graphical-session.target
"
    )
}
fn plist(engine: &Path, path: Option<&str>) -> String {
    let word = |w: &str| {
        let w = w.replace('&', "&amp;").replace('<', "&lt;");
        format!("<string>{}</string>", w.replace('>', "&gt;"))
    };
    let engine = word(&engine.to_string_lossy());
    let path = path.map_or(String::new(), |p| {
        format!("\n        <key>PATH</key>{}", word(p))
    });
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<!-- Written by Argonaut. Its switch is in the settings of the window. -->
<plist version="1.0">
<dict>
    <key>Label</key><string>{LABEL}</string>
    <key>ProgramArguments</key>
    <array>{engine}<string>daemon</string></array>
    <key>EnvironmentVariables</key>
    <dict>
        <key>ARGONAUT_CONTEXT</key><string>1</string>{path}
    </dict>
    <key>RunAtLoad</key><true/>
    <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
    <key>ThrottleInterval</key><integer>2</integer>
    <key>ProcessType</key><string>Interactive</string>
    <key>Umask</key><integer>63</integer>
</dict>
</plist>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_with_any_name_is_one_word() {
        let engine = Path::new("/home/a b/100%/$x/\"q\"/argonaut-engine");
        let text = unit(engine, Some("/a b:/50%:/$y"));
        assert!(
            text.contains("ExecStart=\"/home/a b/100%%/$x/\\\"q\\\"/argonaut-engine\" daemon\n")
        );
        assert!(text.contains("Environment=\"PATH=/a b:/50%%:/$y\"\nRestart="));
        assert!(!unit(engine, None).contains("PATH="));
        let text = plist(Path::new("/A & B/<x>"), Some("/bin"));
        assert!(text.contains("<string>/A &amp; B/&lt;x&gt;</string><string>daemon</string>"));
        assert!(text.contains("<key>PATH</key><string>/bin</string>\n"));
    }
    /// The whole way with the real launchd. `ARGONAUT_ENGINE` says which engine it runs, in the home of this user.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "it starts a service of whoever runs it"]
    fn the_login_runs_it() {
        let engine = PathBuf::from(env::var_os("ARGONAUT_ENGINE").expect("ARGONAUT_ENGINE"));
        assert!(!here(), "there is one already");
        for n in 0..2 {
            let at = Instant::now();
            on(&engine, Some("/usr/bin:/bin")).unwrap();
            assert!(here());
            eprintln!("on, {n}: {:?}", at.elapsed());
        }
        again().unwrap();
        off().unwrap();
        assert!(!here());
        assert!(tell(&["launchctl", "print", &place(true)]).is_err());
        assert!(off().is_err(), "nothing is left to stop");
    }
    /// The system reads it too, where it is here to be asked.
    #[test]
    fn the_system_understands_it() {
        let dir = tempfile::tempdir().unwrap();
        let engine = dir.path().join("a % b $c/argonaut-engine");
        fs::create_dir_all(engine.parent().unwrap()).unwrap();
        fs::copy("/bin/sh", &engine).unwrap();
        let mac = cfg!(target_os = "macos");
        let (name, text, tool): (_, _, &[&str]) = if mac {
            (
                "argonaut.plist",
                plist(&engine, Some("/bin")),
                &["plutil", "-lint"],
            )
        } else {
            (
                UNIT,
                unit(&engine, Some("/bin")),
                &["systemd-analyze", "--user", "verify"],
            )
        };
        let at = dir.path().join(name);
        fs::write(&at, text).unwrap();
        let Ok(out) = Command::new(tool[0]).args(&tool[1..]).arg(&at).output() else {
            return eprintln!("skipped: there is no {}", tool[0]);
        };
        let said = String::from_utf8([out.stdout, out.stderr].concat()).unwrap();
        // it names the unit when it does not like something in it, and says nothing of it otherwise
        assert!(
            if mac {
                out.status.success()
            } else {
                !said.contains(UNIT)
            },
            "{said}"
        );
    }
}

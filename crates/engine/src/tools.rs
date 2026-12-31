use crate::{storage::Paths, stream::Call, *};
use nix::{
    sys::signal::{Signal, killpg},
    unistd::Pid,
};
use regex::Regex;
use std::{fs, os::unix::fs::OpenOptionsExt, process::Stdio, sync::LazyLock, time::Duration};
use tokio::{process::Command, time::timeout};
static INVISIBLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[\x00-\x08\x0b-\x1f\x7f\u200b-\u200f\u2028-\u202e\u2060-\u2069\ufeff]").unwrap()
});
static SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^vars$|secret|token|passw|dsn|private|credential|(^|_)key$|api_?key").unwrap()
});
static ENV: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)TOKEN|SECRET|PASSW|API_?KEY").unwrap());
pub fn redact(data: &mut V) {
    match data {
        V::Object(obj) => {
            for (k, v) in obj {
                if SECRET.is_match(k)
                    && !v.is_null()
                    && !v.is_boolean()
                    && v != ""
                    && v != &json!([])
                    && v != &json!({})
                {
                    *v = json!("(hidden)")
                } else {
                    redact(v)
                }
            }
        }
        V::Array(arr) => arr.iter_mut().for_each(redact),
        _ => {}
    }
}
fn quote(x: &str) -> String {
    if !x.is_empty()
        && x.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_@%+=:,./-".contains(&b))
    {
        x.into()
    } else {
        format!("'{}'", x.replace('\'', "'\"'\"'"))
    }
}
pub struct Job {
    pub part: V,
    pub free: bool,
    argv: Option<Vec<String>>,
    /// Where a command runs when it stands behind the fence.
    pub room: Option<fence::Room>,
}
pub type Outcome = (String, bool);
fn err(msg: &str) -> Outcome {
    (msg.into(), true)
}
impl Job {
    pub async fn plan(call: &Call, step: u64) -> Result<Self, Outcome> {
        let args = &call.args;
        let mut part = json!({"type":"tool","id":token(),"call":call.id,"step":step,"root":false,"why":s(&args["why"]),"state":"ask","output":""});
        if call.name == "run_command" && !s(&args["command"]).trim().is_empty() {
            let command = s(&args["command"]);
            if INVISIBLE.is_match(command) {
                return Err(err("Refused: the command contains invisible characters."));
            }
            part["command"] = json!(command);
            part["root"] = json!(args["root"] == true);
            if args["outside"] == true {
                part["outside"] = json!(true)
            }
            return Ok(Self {
                part,
                free: false,
                argv: None,
                room: None,
            });
        }
        if call.name != "xvii" || !xvii::installed() {
            return Err(err("There is only run_command, with a command."));
        }
        let service = s(&args["service"]);
        let op = s(&args["operation"]);
        let params = args.get("params").cloned().unwrap_or_else(|| json!({}));
        if !list(&generation::schema()[1]["input_schema"]["properties"]["service"]["enum"])
            .contains(&json!(service))
            || args.get("operation").is_some_and(|v| !v.is_string())
            || !params.as_object().is_some_and(|o| {
                o.keys()
                    .all(|k| !k.is_empty() && k.chars().all(|c| c == '_' || c.is_alphanumeric()))
            })
        {
            return Err(err("Refused: no such service or parameters."));
        }
        let output = timeout(
            Duration::from_secs(30),
            Command::new("xvii")
                .args(["api", service])
                .env("NO_COLOR", "1")
                .kill_on_drop(true)
                .stdin(Stdio::null())
                .output(),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .filter(|o| o.status.success())
        .ok_or_else(|| err("The platform does not answer: xvii failed"))?;
        Self::platform(
            part,
            service,
            op,
            params,
            &String::from_utf8_lossy(&output.stdout),
        )
    }
    fn platform(
        mut part: V,
        service: &str,
        op: &str,
        params: V,
        listing: &str,
    ) -> Result<Self, Outcome> {
        static ROW: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r"(?m)^(\w+)[ \t]+(GET|POST|PUT|PATCH|DELETE)[ \t]+\S+[ \t]+(\w+)[ \t]+(.*)$",
            )
            .unwrap()
        });
        let mut options = vec![];
        let mut selected = None;
        for m in ROW.captures_iter(listing) {
            options.push(format!("{}  {}  {}  {}", &m[1], &m[2], &m[3], m[4].trim()));
            if &m[1] == op {
                if selected.is_some() {
                    return Err(err("Refused: ambiguous operation."));
                }
                selected = Some(m)
            }
        }
        if options.is_empty() {
            return Err(err("The platform does not answer: xvii does not answer"));
        }
        let Some(m) = selected else {
            let prefix = if op.is_empty() {
                String::new()
            } else {
                format!("There is no {op}. ")
            };
            return Err((
                format!(
                    "{prefix}Operations: operation, method, risk, what it does\n{}",
                    options.join("\n")
                ),
                !op.is_empty(),
            ));
        };
        let free = &m[2] == "GET"
            && &m[3] == "none"
            && !["secret", "credential", "export", "token", "key_log"]
                .iter()
                .any(|w| op.to_lowercase().contains(w));
        let mut argv = vec!["xvii".into(), "api".into(), service.into(), op.into()];
        for (k, v) in params.as_object().into_iter().flatten() {
            argv.push(match v {
                V::Object(_) | V::Array(_) => format!("{k}:={v}"),
                V::String(v) => format!("{k}={v}"),
                V::Null => format!("{k}=None"),
                _ => format!("{k}={v}"),
            })
        }
        let command = argv.iter().map(|v| quote(v)).collect::<Vec<_>>().join(" ");
        if INVISIBLE.is_match(&command) {
            return Err(err("Refused: the call contains invisible characters."));
        }
        part["command"] = json!(command);
        part["args"] = json!({"service":service,"operation":op,"params":params,"why":part["why"]});
        if part["why"] == "" {
            part["why"] = json!(m[4].trim())
        }
        Ok(Self {
            part,
            free,
            argv: Some(argv),
            room: None,
        })
    }
    /// Put a command behind the fence of its project, or say why it stands outside.
    pub fn fence(&mut self, room: Option<fence::Room>) {
        let Some(room) = room.filter(|_| self.argv.is_none()) else {
            remove(&mut self.part, "outside");
            return;
        };
        let why = if self.part["root"] == true {
            Some("as root")
        } else if self.part["outside"] == true {
            Some("it asks for it")
        } else {
            fence::missing()
        };
        self.part["place"] = json!(if why.is_some() { "outside" } else { "inside" });
        match why {
            Some(why) => self.part["unfenced"] = json!(why),
            None => self.room = Some(room),
        }
    }
    pub async fn run(&self, paths: &Paths, at: &std::path::Path) -> std::io::Result<(i32, String)> {
        let root = self.part["root"] == true;
        let seconds = if root { 600 } else { 180 };
        let dir = paths.state.join("runs");
        storage::private(&dir)?;
        let path = dir.join(s(&self.part["id"]));
        let out = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&path)?;
        let mut cmd = Command::new("sh");
        cmd.args([
            "-c",
            r#"at=$1; shift; "$@"; c=$?; (umask 077; echo "$c" > "$at"); exit "$c""#,
            "sh",
        ])
        .arg(path.with_extension("code"));
        if root {
            cmd.args(argonaut_platform::user::root());
        }
        let limit = argonaut_platform::limit::words(seconds);
        cmd.args(&limit);
        if let Some(room) = &self.room {
            cmd.args(room.argv(false)?);
        }
        if let Some(argv) = &self.argv {
            cmd.args(argv).arg("--yes");
        } else {
            cmd.args(["bash", "-c", s(&self.part["command"])]);
        }
        clean(&mut cmd);
        cmd.stdin(Stdio::null())
            .stdout(out.try_clone()?)
            .stderr(out)
            .current_dir(at)
            .process_group(0);
        if self.room.is_some() {
            unsafe { cmd.pre_exec(argonaut_platform::fence::shut) };
        }
        let mut child = cmd.spawn()?;
        let mut group = Group(child.id());
        // The clock here is the only one on some systems. Elsewhere it is the second.
        let patience = Duration::from_secs(if limit.is_empty() {
            seconds
        } else {
            seconds + 15
        });
        let code = match timeout(patience, child.wait()).await {
            Ok(status) => status?.code().unwrap_or(-1),
            Err(_) => 124,
        };
        if code != 124 {
            group.0 = None
        }
        drop(group);
        let mut text = if self.argv.is_some() {
            tokio::task::spawn_blocking(move || platform_output(&path)).await??
        } else {
            tokio::task::spawn_blocking(move || chats::printed(&path)).await??
        };
        if root && matches!(code, 126 | 127) && !text.trim().starts_with("bash:") {
            text = format!("The user closed the password window or it was refused. {text}")
        }
        if code == 124 {
            text += &format!("\n[stopped after {seconds} seconds]")
        }
        Ok((code, text.trim().to_owned()))
    }
}
/// Keys of the session are not for commands.
pub(crate) fn clean(cmd: &mut Command) {
    for (k, _) in std::env::vars_os() {
        if ENV.is_match(&k.to_string_lossy()) {
            cmd.env_remove(k);
        }
    }
}
pub(crate) struct Group(pub Option<u32>);
impl Drop for Group {
    fn drop(&mut self) {
        if let Some(id) = self.0 {
            let _ = killpg(Pid::from_raw(id as i32), Signal::SIGKILL);
        }
    }
}
pub(crate) fn platform_output(path: &std::path::Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut data = Vec::new();
    fs::File::open(path)?
        .take(16_000_000)
        .read_to_end(&mut data)?;
    let Ok(mut value) = serde_json::from_slice::<V>(&data) else {
        return Ok("Invalid platform response; raw output withheld.".into());
    };
    redact(&mut value);
    let mut text = value.to_string();
    if text.chars().count() >= 24000 {
        text = text.chars().take(24000).collect();
        text += "\n[... cut, ask for less ...]"
    }
    Ok(text)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn policy() {
        let table = "get GET /a none Read a\nedit POST /b none Change b\nget_secret GET /secret none Read secret";
        for (op, free) in [("get", true), ("edit", false), ("get_secret", false)] {
            let job =
                Job::platform(json!({"why":""}), "apps", op, json!({"id":"a b"}), table).unwrap();
            assert_eq!(job.free, free);
            assert!(s(&job.part["command"]).ends_with("'id=a b'"))
        }
        let mut x = json!({"nested":[{"api_key":"foo","token":"x","ok":true}]});
        redact(&mut x);
        assert_eq!(x["nested"][0]["api_key"], "(hidden)");
        assert_eq!(x["nested"][0]["ok"], true)
    }
    #[tokio::test]
    async fn raw() {
        for cmd in ["ls\u{202e}", "\0", "   "] {
            assert!(
                Job::plan(
                    &Call {
                        id: "a".into(),
                        name: "run_command".into(),
                        args: json!({"command":cmd})
                    },
                    0
                )
                .await
                .is_err()
            )
        }
        let job = Job::plan(
            &Call {
                id: "a".into(),
                name: "run_command".into(),
                args: json!({"command":"printf 'a b'","root":true}),
            },
            0,
        )
        .await
        .unwrap();
        assert!(!job.free);
        assert_eq!(job.part["root"], true);
        assert_eq!(job.part["command"], "printf 'a b'")
    }
}

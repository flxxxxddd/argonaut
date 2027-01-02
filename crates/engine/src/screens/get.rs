//! Programs of others that are loaded when someone wants them: Obscura, AXe, and x86sim through its own installer. Each
//! is known by its size and its sha256, and nothing is loaded by itself.
use super::*;
use argonaut_screens::phone::AXE;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    Obscura,
    Axe,
    X86sim,
}
/// What the windows hear of it.
pub type Got = V;

/// The installer of x86sim. It is run as its makers say, and asks its own questions.
pub const X86SIM: &str =
    "https://raw.githubusercontent.com/x86sim/x86sim/main/build/release/install.sh";

impl Part {
    pub fn read(text: &str) -> Option<Self> {
        Some(match text {
            "obscura" => Self::Obscura,
            "axe" => Self::Axe,
            "x86sim" => Self::X86sim,
            _ => return None,
        })
    }
    fn name(self) -> &'static str {
        match self {
            Self::Obscura => "obscura",
            Self::Axe => "axe",
            Self::X86sim => "x86sim",
        }
    }
}
impl Screens {
    /// Loads it, and says to this window how far it is.
    pub fn load(&self, part: Part, window: u64) {
        let me = self.clone();
        std::thread::spawn(move || {
            let name = part.name();
            let say = move |v: V| {
                let mut v = v;
                v["part"] = json!(name);
                protocol::hand(&[window], json!({"screen-get":v}))
            };
            say(json!({"done":0}));
            match me.loads(part, &say) {
                Ok(()) => say(json!({"ok":true,"can":me.can()})),
                Err(e) => say(json!({"error":e})),
            }
        });
    }
    fn loads(&self, part: Part, say: &dyn Fn(V)) -> Result<(), String> {
        let own = self.own();
        storage::private(&own).map_err(|e| e.to_string())?;
        let (url, bytes, hash) = match part {
            Part::Obscura => browser::obscura().ok_or("There is no Obscura for this computer")?,
            Part::Axe => (AXE.0.to_owned(), AXE.1, AXE.2),
            Part::X86sim => return self.x86sim(say),
        };
        let item = argonaut_fetch::Item {
            url: &url,
            bytes,
            hash,
        };
        let file = own.join(format!("{}.tar.gz", part.name()));
        let mut last = Instant::now();
        argonaut_fetch::load(&item, &file, |p| {
            if last.elapsed() > Duration::from_millis(120) {
                last = Instant::now();
                say(json!({"done":p}))
            }
            true
        })?;
        // it comes beside the others only when all of it is there
        let new = tempfile::tempdir_in(&own).map_err(|e| e.to_string())?;
        let done = std::process::Command::new("tar")
            .arg("-xzf")
            .arg(&file)
            .arg("-C")
            .arg(new.path())
            .status();
        std::fs::remove_file(&file).ok();
        if !done.is_ok_and(|s| s.success()) {
            return Err("It could not be unpacked".into());
        }
        let to = own.join(part.name());
        match part {
            Part::Obscura => {
                for n in ["obscura", "obscura-worker"] {
                    let (from, to) = (new.path().join(n), own.join(n));
                    std::fs::rename(from, to).map_err(|e| e.to_string())?
                }
            }
            _ => {
                std::fs::remove_dir_all(&to).ok();
                std::fs::rename(new.path(), &to).map_err(|e| e.to_string())?
            }
        }
        Ok(())
    }
    fn x86sim(&self, say: &dyn Fn(V)) -> Result<(), String> {
        use std::io::{BufRead, BufReader};
        if cfg!(target_os = "macos") {
            return Err("On a Mac the simulator of Xcode is used".into());
        }
        let text = argonaut_fetch::text(X86SIM, 1 << 20)?;
        let file = self.own().join("x86sim-install.sh");
        std::fs::write(&file, text).map_err(|e| e.to_string())?;
        let mut child = std::process::Command::new("sh")
            .arg(&file)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut all = vec![];
        for l in BufReader::new(child.stdout.take().expect("a pipe"))
            .lines()
            .map_while(Result::ok)
        {
            let l = argonaut_screens::serve::colorless(&l);
            if !l.trim().is_empty() {
                say(json!({"said":l}));
                all.push(l)
            }
        }
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        std::fs::remove_file(&file).ok();
        if out.status.success() {
            return Ok(());
        }
        let e = String::from_utf8_lossy(&out.stderr);
        let last = e.trim().lines().last().map(str::to_owned).or(all.pop());
        Err(last.unwrap_or_else(|| "Its installer has failed".into()))
    }
}

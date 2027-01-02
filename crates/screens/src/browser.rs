//! Which browser draws the pages: one that is there already, started without a window and with a folder of its own, or
//! Obscura, or one that runs somewhere and is spoken with.
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use argonaut_platform::which;
use serde::Serialize;
use serde_json::{Value as V, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    process::{Child, Command},
};

use crate::{face::Face, page::Page, wire::Wire};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Found {
    /// `helium`, and `obscura`
    pub id: String,
    pub name: String,
    pub path: PathBuf,
}
type Known = (
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static str,
);
/// By its name: its programs, and its folder on a Mac. The first that is there is taken.
#[rustfmt::skip]
const KNOWN: [Known; 8] = [
    ("helium", "Helium", &["helium-browser", "helium"], "Helium.app/Contents/MacOS/Helium"),
    ("chrome", "Chrome", &["google-chrome-stable", "google-chrome", "google-chrome-beta"], "Google Chrome.app/Contents/MacOS/Google Chrome"),
    ("chromium", "Chromium", &["chromium", "chromium-browser", "ungoogled-chromium"], "Chromium.app/Contents/MacOS/Chromium"),
    ("brave", "Brave", &["brave-browser", "brave", "brave-browser-stable"], "Brave Browser.app/Contents/MacOS/Brave Browser"),
    ("edge", "Edge", &["microsoft-edge-stable", "microsoft-edge"], "Microsoft Edge.app/Contents/MacOS/Microsoft Edge"),
    ("vivaldi", "Vivaldi", &["vivaldi-stable", "vivaldi"], "Vivaldi.app/Contents/MacOS/Vivaldi"),
    ("thorium", "Thorium", &["thorium-browser"], "Thorium.app/Contents/MacOS/Thorium"),
    ("opera", "Opera", &["opera"], "Opera.app/Contents/MacOS/Opera"),
];
/// Every browser that is here. `own` is the folder that Obscura is loaded into.
pub fn all(own: &Path) -> Vec<Found> {
    let mut out = vec![];
    for (id, name, programs, app) in KNOWN {
        let path = if cfg!(target_os = "macos") {
            let home = std::env::var_os("HOME").map(PathBuf::from);
            [
                Some(PathBuf::from("/Applications")),
                home.map(|h| h.join("Applications")),
            ]
            .into_iter()
            .flatten()
            .map(|d| d.join(app))
            .find(|p| p.is_file())
        } else {
            programs.iter().find_map(|p| which(p))
        };
        if let Some(path) = path {
            out.push(Found {
                id: id.into(),
                name: name.into(),
                path,
            })
        }
    }
    let path = Some(own.join("obscura"))
        .filter(|p| p.is_file())
        .or_else(|| which("obscura"));
    if let Some(path) = path {
        out.push(Found {
            id: "obscura".into(),
            name: "Obscura".into(),
            path,
        })
    }
    out
}

/// What is loaded when Obscura is wanted: its file, how large it is, and its sha256.
pub const OBSCURA: &str = "0.3.0";
pub fn obscura() -> Option<(String, u64, &'static str)> {
    let (name, bytes, hash) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => (
            "x86_64-linux",
            72_801_959,
            "ec768f4ebe0148c32985e62114397a86974691e9f0364d14b24057aab4df1bdd",
        ),
        ("linux", "aarch64") => (
            "aarch64-linux",
            70_671_125,
            "36175040350220dcb4b73624b5b056aa975b6fcb4a455f1e58ace0bcf7366082",
        ),
        ("macos", "aarch64") => (
            "aarch64-macos",
            68_342_628,
            "74a613f48712f0d2668599d71819db5087e86e23617b4f4c4fbb498d71d606c8",
        ),
        ("macos", "x86_64") => (
            "x86_64-macos",
            70_578_810,
            "5f3f756a7c8f576179527db4f748bc995a9e1239851e52d192dde985e17b35ec",
        ),
        _ => return None,
    };
    let url = format!(
        "https://github.com/h4ckf0r0day/obscura/releases/download/v{OBSCURA}/obscura-{name}.tar.gz"
    );
    Some((url, bytes, hash))
}

pub struct Browser {
    pub(crate) wire: Wire,
    pub id: String,
    pub name: String,
    child: Mutex<Option<Child>>,
}
impl Browser {
    pub async fn start(found: &Found, profile: &Path) -> Result<Arc<Self>, String> {
        std::fs::create_dir_all(profile).map_err(|e| e.to_string())?;
        if found.id == "obscura" {
            return Self::obscura(found, profile).await;
        }
        calm(profile);
        let mut args: Vec<String> = [
            "--headless=new",
            "--remote-debugging-pipe",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-sync",
            "--disable-background-networking",
            "--disable-component-update",
            "--disable-default-apps",
            "--disable-extensions",
            "--disable-search-engine-choice-screen",
            // what nobody looks at is drawn all the same
            "--disable-background-timer-throttling",
            "--disable-backgrounding-occluded-windows",
            "--disable-renderer-backgrounding",
            // a click that comes before the first picture is drawn counts as well
            "--allow-pre-commit-input",
            // its own folder holds no passwords, so it asks for no key ring
            "--password-store=basic",
            "--use-mock-keychain",
            "--mute-audio",
            "--hide-crash-restore-bubble",
            // the pictures that move have as many dots as those that rest
            "--force-device-scale-factor=2",
            "--force-color-profile=srgb",
            "--enable-gpu",
            "--enable-unsafe-swiftshader",
        ]
        .map(String::from)
        .to_vec();
        // without it a browser does not start as root, and the machines that test us are often root
        if std::env::var_os("ARGONAUT_BROWSER_NO_SANDBOX").is_some() {
            args.push("--no-sandbox".into())
        }
        args.push(format!("--user-data-dir={}", profile.display()));
        args.push("about:blank".into());
        let (wire, child) = Wire::start(&found.path, &args)?;
        let me = Self {
            wire,
            id: found.id.clone(),
            name: found.name.clone(),
            child: Mutex::new(Some(child)),
        };
        let me = me.greet().await;
        let me = me.map_err(|e| format!("{} does not start: {e}", found.name))?;
        if cfg!(not(target_os = "linux")) && found.id == "helium" {
            me.hushes().await
        }
        Ok(me)
    }
    /// What `calm` has written counts on Linux only: elsewhere such a setting has to be signed by the browser. So the
    /// blocker is closed there as soon as it is up, before there is a page.
    async fn hushes(&self) {
        for _ in 0..60 {
            let with = json!({"filter":[{"type":"background_page"}]});
            let all = self.wire.ask("", "Target.getTargets", with).await;
            let all = all.unwrap_or_default();
            let mut all = all["targetInfos"].as_array().into_iter().flatten();
            let it = all.find(|t| t["url"].as_str().is_some_and(|u| u.contains(BLOCKER)));
            if let Some(it) = it {
                let with = json!({"targetId":it["targetId"]});
                self.wire.ask("", "Target.closeTarget", with).await.ok();
                return;
            }
            tokio::time::sleep(Duration::from_millis(40)).await
        }
    }
    async fn greet(self) -> Result<Arc<Self>, String> {
        self.wire.ask("", "Browser.getVersion", json!({})).await?;
        // a file that a page sends is not wanted here
        let deny = json!({"behavior":"deny"});
        self.wire.tell("", "Browser.setDownloadBehavior", deny);
        Ok(Arc::new(self))
    }
    async fn obscura(found: &Found, profile: &Path) -> Result<Arc<Self>, String> {
        let door = free_door().await?;
        let word = word();
        let child = Command::new(&found.path)
            .args([
                "serve",
                "--quiet",
                "--allow-private-network",
                "--allow-file-access",
                "--port",
            ])
            .arg(door.to_string())
            .arg("--storage-dir")
            .arg(profile.join("obscura"))
            .env("OBSCURA_CDP_TOKEN", &word)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("Obscura does not start: {e}"))?;
        let at = format!("ws://127.0.0.1:{door}/devtools/browser");
        let mut last = String::new();
        for _ in 0..60 {
            match Wire::reach(&at, Some(&word)).await {
                Ok(wire) => {
                    let me = Self {
                        wire,
                        id: found.id.clone(),
                        name: found.name.clone(),
                        child: Mutex::new(Some(child)),
                    };
                    return me.greet().await;
                }
                Err(e) => last = e,
            }
            tokio::time::sleep(Duration::from_millis(100)).await
        }
        Err(format!("Obscura does not answer: {last}"))
    }
    /// One that runs already: `http://127.0.0.1:9222`, or its whole `ws://` address.
    pub async fn reach(address: &str) -> Result<Arc<Self>, String> {
        let address = address.trim().trim_end_matches('/');
        let at = if address.starts_with("ws://") {
            address.to_owned()
        } else {
            let asked = format!("{}/json/version", address.trim_start_matches("http://"));
            if address.starts_with("https://") || address.starts_with("wss://") {
                return Err("only an address that begins with http:// or ws:// is known here. For one far away, put a tunnel before it".into());
            }
            let said = get(&asked).await?;
            let said: V = serde_json::from_str(&said).map_err(|_| "no browser answers there")?;
            let at = said["webSocketDebuggerUrl"].as_str();
            at.ok_or("no browser answers there")?.to_owned()
        };
        let me = Self {
            wire: Wire::reach(&at, None).await?,
            id: "address".into(),
            name: crate::host(&at),
            child: Mutex::new(None),
        };
        me.greet().await
    }
    pub fn up(&self) -> bool {
        self.wire.up()
    }
    /// A new page. All that is known of it is kept in `face`.
    pub async fn page(self: &Arc<Self>, face: Arc<Face>) -> Result<Page, String> {
        Page::new(self.clone(), face).await
    }
    pub async fn close(&self) {
        let child = self.child.lock().unwrap().take();
        if let Some(mut child) = child {
            self.wire.tell("", "Browser.close", json!({}));
            let end = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
            if end.is_err() {
                child.kill().await.ok();
            }
            self.wire.ended().await
        }
    }
}
const BLOCKER: &str = "blockjmkbacgjkknlgpkjjiijinjdanf";
/// Helium brings a blocker of its own, which would load a page for a second time when it has woken up, and hide parts
/// of it. In this folder it is switched off.
fn calm(profile: &Path) {
    let file = profile.join("Default/Preferences");
    if !file.exists() {
        let off = json!({"extensions":{"settings":{BLOCKER:{"disable_reasons":[1],"state":0}}}});
        std::fs::create_dir_all(profile.join("Default")).ok();
        std::fs::write(file, off.to_string()).ok();
    }
}
/// A door that nobody uses.
pub(crate) async fn free_door() -> Result<u16, String> {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await;
    let at = l.and_then(|l| l.local_addr()).map_err(|e| e.to_string())?;
    Ok(at.port())
}
/// Nobody else can guess it.
fn word() -> String {
    use std::io::Read;
    let mut b = [0u8; 24];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        f.read_exact(&mut b).ok();
    }
    b.iter().map(|b| format!("{b:02x}")).collect()
}
/// A short answer of a server close by: `127.0.0.1:9222/json/version`.
pub(crate) async fn get(at: &str) -> Result<String, String> {
    let (host, path) = at.split_once('/').unwrap_or((at, ""));
    let host = if host.contains(':') {
        host.to_owned()
    } else {
        format!("{host}:80")
    };
    let ask = async {
        let mut s = TcpStream::connect(&host).await?;
        let head = format!("GET /{path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
        s.write_all(head.as_bytes()).await?;
        let mut all = vec![];
        s.take(1 << 20).read_to_end(&mut all).await?;
        Ok::<_, std::io::Error>(all)
    };
    let all = tokio::time::timeout(Duration::from_secs(5), ask)
        .await
        .map_err(|_| "nobody answers there")?
        .map_err(|_| "nobody answers there")?;
    let text = String::from_utf8_lossy(&all);
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let good = head.split(' ').nth(1).is_some_and(|c| c.starts_with('2'));
    good.then(|| body.to_owned())
        .ok_or_else(|| "nobody answers there".into())
}

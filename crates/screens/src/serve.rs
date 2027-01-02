//! The server that a project shows its page with: which command begins it, and at which address it is then. Plain files
//! need none of their own, they are served from here.
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};

use regex::Regex;
use serde_json::Value as V;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    process::{Child, Command},
    sync::watch,
};

use crate::{
    browser::get,
    face::{Face, Row},
};

/// How a project is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    /// nothing: the files are served as they are
    pub command: String,
    pub name: String,
    /// the folder it begins in
    pub at: PathBuf,
}
/// The first is the best guess.
pub fn ways(root: &Path) -> Vec<Way> {
    let mut out = vec![];
    let near = ["", "web", "frontend", "client", "app", "site", "www", "ui"];
    for at in near.iter().map(|n| root.join(n)).filter(|p| p.is_dir()) {
        out.extend(here(&at));
        if !out.is_empty() {
            break;
        }
    }
    if out.is_empty() {
        for at in ["public", "dist", "build", "docs", "_site"].map(|n| root.join(n)) {
            out.extend(plain(&at))
        }
    }
    out
}
fn here(at: &Path) -> Vec<Way> {
    let way = |command: String, name: &str| Way {
        command,
        name: name.into(),
        at: at.into(),
    };
    let has = |n: &str| at.join(n).is_file();
    let mut out = vec![];
    if let Some(p) = std::fs::read_to_string(at.join("package.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<V>(&t).ok())
    {
        let run = match () {
            _ if has("bun.lock") || has("bun.lockb") => "bun run",
            _ if has("pnpm-lock.yaml") => "pnpm run",
            _ if has("yarn.lock") => "yarn",
            _ => "npm run",
        };
        for name in ["dev", "start", "serve", "develop", "preview"] {
            if let Some(line) = p["scripts"][name].as_str() {
                let what = line.split_whitespace().next().unwrap_or(name);
                let what = what.rsplit('/').next().unwrap_or(what).to_owned();
                out.push(way(format!("{run} {name}"), &what))
            }
        }
    }
    let python = "python3 -u manage.py runserver 127.0.0.1:0";
    for (file, command, name) in [
        ("Trunk.toml", "trunk serve", "trunk"),
        ("hugo.toml", "hugo server", "hugo"),
        ("_config.yml", "bundle exec jekyll serve", "jekyll"),
        ("mkdocs.yml", "mkdocs serve", "mkdocs"),
        ("book.toml", "mdbook serve", "mdbook"),
        ("artisan", "php artisan serve", "laravel"),
        ("bin/rails", "bin/rails server", "rails"),
        ("manage.py", python, "django"),
        ("deno.json", "deno task dev", "deno"),
    ] {
        if has(file) {
            out.push(way(command.into(), name))
        }
    }
    out.extend(plain(at));
    out
}
fn plain(at: &Path) -> Option<Way> {
    at.join("index.html").is_file().then(|| Way {
        command: String::new(),
        name: "index.html".into(),
        at: at.into(),
    })
}

static COLOR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]|\x1b\][^\x07]*(\x07|\x1b\\)|\r").unwrap());
static ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"https?://(localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\]|[\w-]+\.localhost)(:\d{2,5})?[^\s'\x22<>)\]]*",
    )
    .unwrap()
});
/// The address in a line of a server, as one can open it.
pub fn address(line: &str) -> Option<String> {
    let found = ADDRESS.find(line)?.as_str();
    let found = found.trim_end_matches(['.', ',', ';', ':']);
    let found = found
        .replacen("0.0.0.0", "localhost", 1)
        .replacen("[::]", "localhost", 1);
    Some(found)
}
pub fn colorless(line: &str) -> String {
    COLOR.replace_all(line, "").trim_end().to_owned()
}

/// A server that runs, and ends with this.
pub struct Server {
    pub name: String,
    /// where its page is, as soon as it has said so
    pub url: watch::Receiver<String>,
    /// how it has ended
    pub over: watch::Receiver<Option<i32>>,
    /// the last of what it has printed
    lines: Arc<Mutex<Vec<String>>>,
    group: Option<i32>,
    task: tokio::task::JoinHandle<()>,
}
impl Server {
    /// `command` is ready to run but for what becomes of its output.
    pub fn run(name: &str, mut command: Command, face: Arc<Face>) -> Result<Self, String> {
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("it does not start: {e}"))?;
        let group = child.id().map(|p| p as i32);
        let (url, at) = watch::channel(String::new());
        let (end, over) = watch::channel(None);
        let lines: Arc<Mutex<Vec<String>>> = Arc::default();
        let url = Arc::new(url);
        let hear = |from: Box<dyn AsyncRead + Unpin + Send>| {
            hears(from, url.clone(), lines.clone(), face.clone())
        };
        let (a, b) = (
            hear(Box::new(child.stdout.take().expect("a pipe"))),
            hear(Box::new(child.stderr.take().expect("a pipe"))),
        );
        let task = tokio::spawn(async move {
            tokio::join!(a, b);
            let code = ended(&mut child).await;
            end.send_replace(Some(code));
        });
        Ok(Self {
            name: name.into(),
            url: at,
            over,
            lines,
            group,
            task,
        })
    }
    /// The files of a folder, as they are.
    pub async fn files(root: PathBuf) -> Result<Self, String> {
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        let l = TcpListener::bind("127.0.0.1:0").await;
        let l = l.map_err(|e| e.to_string())?;
        let door = l.local_addr().map_err(|e| e.to_string())?.port();
        let (_, at) = watch::channel(format!("http://localhost:{door}/"));
        let (end, over) = watch::channel(None);
        let task = tokio::spawn(async move {
            let _end = end;
            while let Ok((s, _)) = l.accept().await {
                let root = root.clone();
                tokio::spawn(async move {
                    let most = Duration::from_secs(30);
                    tokio::time::timeout(most, give(s, &root)).await.ok();
                });
            }
        });
        Ok(Self {
            name: "files".into(),
            url: at,
            over,
            lines: Arc::default(),
            group: None,
            task,
        })
    }
    /// Until its page can be opened. Most servers say where it is, and a few only listen.
    pub async fn ready(&mut self, most: Duration) -> Result<String, String> {
        let end = tokio::time::Instant::now() + most;
        loop {
            let at = self.url.borrow().clone();
            if !at.is_empty() {
                // it is said a little before it is so
                let near = at
                    .trim_start_matches("http://")
                    .trim_start_matches("https://");
                for _ in 0..40 {
                    let host = near.split('/').next().unwrap_or(near);
                    if at.starts_with("https") || TcpStream::connect(door(host)).await.is_ok() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await
                }
                return Ok(at);
            }
            if let Some(code) = *self.over.borrow() {
                return Err(format!(
                    "the server has ended with {code}.\n{}",
                    self.tail(30)
                ));
            }
            if tokio::time::Instant::now() > end {
                for p in [3000, 5173, 8080, 8000, 4321, 4200] {
                    if self.tail(200).contains(&p.to_string())
                        && get(&format!("127.0.0.1:{p}/")).await.is_ok()
                    {
                        return Ok(format!("http://localhost:{p}/"));
                    }
                }
                return Err(format!(
                    "the server runs, but has not said at which address. Open it by hand.\n{}",
                    self.tail(30)
                ));
            }
            tokio::select! {
                _ = self.url.changed() => {}
                _ = tokio::time::sleep(Duration::from_millis(200)) => {}
            }
        }
    }
    pub fn tail(&self, n: usize) -> String {
        let lines = self.lines.lock().unwrap();
        lines[lines.len().saturating_sub(n)..].join("\n")
    }
    pub fn runs(&self) -> bool {
        self.over.borrow().is_none()
    }
    pub fn stop(&self) {
        if let Some(g) = self.group.filter(|_| self.runs()) {
            argonaut_platform::limit::end(g)
        }
        if self.group.is_none() {
            self.task.abort()
        }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop()
    }
}
/// `localhost` and its door, for a connection.
fn door(host: &str) -> String {
    match host.rsplit_once(':') {
        Some((_, p)) if p.parse::<u16>().is_ok() => host.into(),
        _ => format!("{host}:80"),
    }
}
async fn ended(child: &mut Child) -> i32 {
    child.wait().await.ok().and_then(|s| s.code()).unwrap_or(-1)
}
async fn hears(
    from: Box<dyn AsyncRead + Unpin + Send>,
    url: Arc<watch::Sender<String>>,
    lines: Arc<Mutex<Vec<String>>>,
    face: Arc<Face>,
) {
    let mut from = BufReader::new(from);
    let mut line = vec![];
    while from.read_until(b'\n', &mut line).await.is_ok_and(|n| n > 0) {
        let text = colorless(&String::from_utf8_lossy(&line));
        line.clear();
        if text.trim().is_empty() {
            continue;
        }
        if url.borrow().is_empty()
            && let Some(at) = address(&text)
        {
            url.send_replace(at);
        }
        {
            let mut lines = lines.lock().unwrap();
            lines.push(text.clone());
            if lines.len() > 500 {
                lines.drain(..100);
            }
        }
        face.say(Row {
            kind: "server",
            text,
            ..Default::default()
        })
    }
}

/// Answers one question for a file below `root`, and for nothing else.
async fn give(s: TcpStream, root: &Path) -> std::io::Result<()> {
    let mut s = BufReader::new(s);
    let mut first = String::new();
    (&mut s).take(8192).read_line(&mut first).await?;
    let mut host = String::new();
    loop {
        let mut l = String::new();
        if (&mut s).take(8192).read_line(&mut l).await? == 0 || l.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = l.split_once(':')
            && k.eq_ignore_ascii_case("host")
        {
            host = v.trim().to_owned()
        }
    }
    let mut words = first.split_whitespace();
    let (way, path) = (
        words.next().unwrap_or_default(),
        words.next().unwrap_or("/"),
    );
    // a page from elsewhere can send its name here, and is not answered
    let near = crate::own(&format!("http://{host}/"));
    let found = match way {
        "GET" | "HEAD" if near => file(root, path),
        _ => None,
    };
    let (code, kind, body) = match found {
        Some((p, kind)) => ("200 OK", kind, tokio::fs::read(&p).await?),
        None => (
            "404 Not Found",
            "text/plain; charset=utf-8",
            b"there is no such file".to_vec(),
        ),
    };
    let head = format!(
        "HTTP/1.1 {code}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let mut s = s.into_inner();
    s.write_all(head.as_bytes()).await?;
    if way != "HEAD" {
        s.write_all(&body).await?
    }
    s.shutdown().await
}
fn file(root: &Path, asked: &str) -> Option<(PathBuf, &'static str)> {
    let path = asked.split(['?', '#']).next()?;
    let mut raw = vec![];
    let mut b = path.bytes();
    while let Some(c) = b.next() {
        raw.push(match c {
            b'%' => {
                let two = [b.next()?, b.next()?];
                u8::from_str_radix(std::str::from_utf8(&two).ok()?, 16).ok()?
            }
            c => c,
        })
    }
    let path = String::from_utf8(raw).ok()?;
    let hidden = path.split('/').any(|p| p.starts_with('.'));
    if hidden || path.contains('\0') {
        return None;
    }
    let mut at = root.join(path.trim_start_matches('/'));
    if at.is_dir() {
        at = at.join("index.html")
    }
    if !at.is_file() {
        // the addresses of a program of one page, and pages without their ending
        let page = at.with_extension("html");
        at = if page.is_file() {
            page
        } else if at.extension().is_none() {
            root.join("index.html")
        } else {
            return None;
        }
    }
    // a link does not lead out of it
    let at = at.canonicalize().ok().filter(|p| p.starts_with(root))?;
    let kind = match at.extension().and_then(|e| e.to_str()).unwrap_or_default() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "wasm" => "application/wasm",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "pdf" => "application/pdf",
        "txt" | "md" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    };
    Some((at, kind))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses_in_what_a_server_prints() {
        let a = |t: &str| address(&colorless(t));
        assert_eq!(
            a(
                "  \x1b[32m➜\x1b[39m  Local:   \x1b[36mhttp://localhost:\x1b[1m5173\x1b[22m/\x1b[39m"
            ),
            Some("http://localhost:5173/".into())
        );
        assert_eq!(
            a("Listening on http://0.0.0.0:8000."),
            Some("http://localhost:8000".into())
        );
        assert_eq!(
            a("- Local: http://localhost:3000, and"),
            Some("http://localhost:3000".into())
        );
        assert_eq!(a("see https://vite.dev/config"), None);
        assert_eq!(a("http://192.168.0.2:5173/"), None);
    }
    #[test]
    fn how_a_project_is_shown() {
        let d = tempfile::tempdir().unwrap();
        let w = |n: &str, t: &str| {
            let p = d.path().join(n);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap()
        };
        assert!(ways(d.path()).is_empty());
        w("public/index.html", "x");
        assert_eq!(ways(d.path())[0].at, d.path().join("public"));
        w("index.html", "x");
        assert_eq!(ways(d.path())[0].command, "");
        w(
            "package.json",
            r#"{"scripts":{"dev":"node_modules/.bin/vite --open","build":"x","start":"node a.js"}}"#,
        );
        w("pnpm-lock.yaml", "");
        let all = ways(d.path());
        assert_eq!(
            (all[0].command.as_str(), all[0].name.as_str()),
            ("pnpm run dev", "vite")
        );
        assert_eq!(all.len(), 3);
    }
    #[tokio::test]
    async fn files_and_only_these() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("site");
        std::fs::create_dir_all(root.join("a b")).unwrap();
        std::fs::write(d.path().join("key.txt"), "secret").unwrap();
        std::fs::write(root.join("index.html"), "first").unwrap();
        std::fs::write(root.join("about.html"), "second").unwrap();
        std::fs::write(root.join("a b/c.txt"), "third").unwrap();
        std::fs::write(root.join(".env"), "secret").unwrap();
        std::os::unix::fs::symlink(d.path().join("key.txt"), root.join("out.txt")).unwrap();
        let mut s = Server::files(root).await.unwrap();
        let at = s.ready(Duration::from_secs(1)).await.unwrap();
        let at = at.trim_start_matches("http://").trim_end_matches('/');
        let ask = async |p: &str| get(&format!("{at}/{p}")).await;
        assert_eq!(ask("").await.unwrap(), "first");
        assert_eq!(ask("about").await.unwrap(), "second");
        assert_eq!(ask("a%20b/c.txt?x=1").await.unwrap(), "third");
        assert_eq!(ask("some/route").await.unwrap(), "first");
        for p in [
            "../key.txt",
            "%2e%2e/key.txt",
            ".env",
            "out.txt",
            "none.png",
            "a%zz",
        ] {
            assert!(ask(p).await.is_err(), "{p}")
        }
    }
    #[tokio::test]
    async fn a_server_says_where_it_is_and_ends_with_all_of_it() {
        let door = crate::browser::free_door().await.unwrap();
        let d = tempfile::tempdir().unwrap();
        let mut c = Command::new("/bin/sh");
        let text = format!(
            "echo begins; python3 -c \"import http.server as h; print('on http://0.0.0.0:{door}/', flush=True); h.HTTPServer(('127.0.0.1', {door}), h.SimpleHTTPRequestHandler).serve_forever()\""
        );
        c.arg("-c").arg(text).current_dir(d.path());
        let face: Arc<Face> = Arc::default();
        let mut s = Server::run("test", c, face.clone()).unwrap();
        let at = s.ready(Duration::from_secs(10)).await.unwrap();
        assert_eq!(at, format!("http://localhost:{door}/"));
        assert_eq!(face.rows(0)[0].text, "begins");
        assert!(get(&format!("127.0.0.1:{door}/")).await.is_ok());
        drop(s);
        for _ in 0..50 {
            if get(&format!("127.0.0.1:{door}/")).await.is_err() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await
        }
        panic!("it still runs")
    }
    #[tokio::test]
    async fn one_that_fails_says_why() {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", "echo 'no module vite' >&2; exit 3"]);
        let mut s = Server::run("test", c, Arc::default()).unwrap();
        let e = s.ready(Duration::from_secs(5)).await.unwrap_err();
        assert!(e.contains("ended with 3") && e.contains("no module"), "{e}");
    }
}

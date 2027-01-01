//! The engine as a process of our own. It passes lines on to one that runs on its own already, or does the work itself.
use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use argonaut_protocol::Line;

const AGAIN: Duration = Duration::from_secs(3);

#[derive(Debug)]
pub enum News {
    Up,
    Line(Line),
    /// it has ended, or could not be started. It is tried again in a moment.
    Down(String),
}
/// The way to the engine. It ends with this value.
pub struct Wire {
    tx: mpsc::Sender<String>,
    shut: Arc<AtomicBool>,
    pipe: Pipe,
}
type Pipe = Arc<Mutex<Option<ChildStdin>>>;

/// Where the engine is: `ARGONAUT_ENGINE`, beside this program, or anywhere on the way.
pub fn engine() -> PathBuf {
    const NAME: &str = "argonaut-engine";
    std::env::var_os("ARGONAUT_ENGINE")
        .map(PathBuf::from)
        .or_else(|| {
            let beside = std::env::current_exe().ok()?.with_file_name(NAME);
            beside.is_file().then_some(beside)
        })
        .or_else(|| argonaut_platform::which(NAME))
        .unwrap_or_else(|| NAME.into())
}

impl Wire {
    /// `path` finds the `PATH` for the engine and all it starts, when it should not be ours. It may take its time.
    pub fn start(
        engine: PathBuf,
        path: impl FnOnce() -> Option<String> + Send + 'static,
    ) -> (Self, async_channel::Receiver<News>) {
        let (news, heard) = async_channel::unbounded();
        let (tx, rx) = mpsc::channel::<String>();
        let shut = Arc::new(AtomicBool::new(false));
        let pipe = Pipe::default();
        thread::spawn({
            let (pipe, shut) = (pipe.clone(), shut.clone());
            move || {
                for line in rx {
                    // An engine that does not read holds up this thread and nobody else.
                    let Some(mut to) = pipe.lock().unwrap().take() else {
                        continue;
                    };
                    if to.write_all(line.as_bytes()).is_ok() {
                        let mut pipe = pipe.lock().unwrap();
                        // a new one may be there already, or nobody wants it any more
                        if pipe.is_none() && !shut.load(Ordering::Relaxed) {
                            *pipe = Some(to)
                        }
                    }
                }
            }
        });
        thread::spawn({
            let (pipe, shut) = (pipe.clone(), shut.clone());
            move || {
                let path = path();
                while !shut.load(Ordering::Relaxed) {
                    let end = run(&engine, path.as_deref(), &pipe, &news);
                    if shut.load(Ordering::Relaxed) || news.send_blocking(News::Down(end)).is_err()
                    {
                        return;
                    }
                    thread::sleep(AGAIN)
                }
            }
        });
        (Self { tx, shut, pipe }, heard)
    }
    pub fn say(&self, line: String) {
        let _ = self.tx.send(line);
    }
}
impl Drop for Wire {
    fn drop(&mut self) {
        self.shut.store(true, Ordering::Relaxed);
        self.pipe.lock().unwrap().take();
    }
}
fn run(
    engine: &PathBuf,
    path: Option<&str>,
    pipe: &Pipe,
    news: &async_channel::Sender<News>,
) -> String {
    let mut cmd = Command::new(engine);
    cmd.arg("serve")
        // it greets a window that says it can do this
        .env("ARGONAUT_CONTEXT", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    if let Some(path) = path {
        cmd.env("PATH", path);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return format!("the engine does not start: {e}"),
    };
    *pipe.lock().unwrap() = child.stdin.take();
    let _ = news.send_blocking(News::Up);
    let out = BufReader::new(child.stdout.take().expect("it is piped"));
    for line in out.lines().map_while(Result::ok) {
        if news.send_blocking(News::Line(Line::read(&line))).is_err() {
            break;
        }
    }
    pipe.lock().unwrap().take();
    match child.wait() {
        Ok(s) if s.success() => "the engine has ended".into(),
        Ok(s) => format!("the engine has ended: {s}"),
        Err(e) => e.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use argonaut_protocol::Event;
    use std::os::unix::fs::PermissionsExt;

    fn fake(dir: &std::path::Path, script: &str) -> PathBuf {
        // not open for writing in here, or a test beside this one could make it "text file busy"
        let (from, at) = (dir.join("text"), dir.join("engine"));
        std::fs::write(&from, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&from, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::remove_file(&at).ok();
        let made = Command::new("cp").args([&from, &at]).status().unwrap();
        assert!(made.success());
        at
    }
    fn next(rx: &async_channel::Receiver<News>) -> News {
        let end = std::time::Instant::now() + Duration::from_secs(9);
        loop {
            match rx.try_recv() {
                Ok(n) => return n,
                Err(_) if std::time::Instant::now() < end => {
                    thread::sleep(Duration::from_millis(5))
                }
                Err(e) => panic!("{e}"),
            }
        }
    }
    #[test]
    fn it_hears_what_it_says_and_starts_again() {
        let dir = std::env::temp_dir().join(format!("argonaut-wire-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let echo = fake(&dir, r#"read -r x; echo "{\"note\":\"$PATH $x\"}""#);
        let (wire, rx) = Wire::start(echo, || Some("/bin".into()));
        for _ in 0..2 {
            assert!(matches!(next(&rx), News::Up));
            wire.say("hi\n".into());
            let News::Line(l) = next(&rx) else { panic!() };
            assert_eq!(l.events, [Event::Note("/bin hi".into())]);
            assert!(matches!(next(&rx), News::Down(_)));
        }
        drop(wire);
        std::fs::remove_dir_all(dir).unwrap()
    }
    #[test]
    fn it_says_why_it_does_not_start() {
        let (_wire, rx) = Wire::start("/nowhere/engine".into(), || None);
        let News::Down(why) = next(&rx) else { panic!() };
        assert!(why.starts_with("the engine does not start"));
    }
}

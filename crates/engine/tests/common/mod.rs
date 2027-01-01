pub mod server;
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};
/// Put a program of the system into the folder of a test, in the place of what is there.
/// Systems keep them in different folders, and not every system has each of them.
pub fn link(bin: &Path, tool: &str) {
    let at = bin.join(tool);
    let _ = std::fs::remove_file(&at);
    let from = ["/usr/bin", "/bin"].map(|dir| Path::new(dir).join(tool));
    if let Some(from) = from.iter().find(|p| p.exists()) {
        std::os::unix::fs::symlink(from, at).unwrap()
    }
}
/// For an event that comes at once. A computer with much to do may take its time.
pub const LONG: Duration = Duration::from_secs(20);
pub struct Hub {
    pub child: Child,
    rx: mpsc::Receiver<Value>,
}
impl Hub {
    pub fn start(root: &Path) -> Self {
        Self::run(Command::new(env!("CARGO_BIN_EXE_argonaut-engine")), root)
    }
    /// The same agent behind another command line.
    pub fn run(command: Command, root: &Path) -> Self {
        Self::with(command, root, &[])
    }
    /// With more of an environment.
    pub fn with(mut command: Command, root: &Path, more: &[(&str, &str)]) -> Self {
        let mut child = command
            .env_clear()
            .env("HOME", root)
            .env("SHELL", "/bin/bash")
            .env("PATH", root.join("bin"))
            .env("XDG_CONFIG_HOME", root.join("cfg"))
            .env("XDG_STATE_HOME", root.join("state"))
            .env("XDG_RUNTIME_DIR", root.join("run"))
            .env("XDG_SESSION_ID", "test-1")
            .env("NO_PROXY", "*")
            .env("ARGONAUT_FAST_CLOCK", "1")
            .envs(more.iter().copied())
            .arg("serve")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let out = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                assert!(!line.contains("sk-fixture"));
                // Every line of every test is one a window can read whole.
                let faults = argonaut_protocol::Line::read(&line).faults;
                assert!(faults.is_empty(), "{faults:?}: {line}");
                if tx.send(serde_json::from_str(&line).unwrap()).is_err() {
                    break;
                }
            }
        });
        Self { child, rx }
    }
    pub fn send(&mut self, c: Value) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{c}").unwrap()
    }
    #[allow(dead_code)]
    pub fn next(&self) -> Value {
        self.rx.recv_timeout(LONG).unwrap()
    }
    /// For a run with more events than an ordinary answer has.
    #[allow(dead_code)]
    pub fn wait_long(&self, key: &str, secs: u64) -> Value {
        let end = std::time::Instant::now() + Duration::from_secs(secs);
        while let Some(left) = end.checked_duration_since(std::time::Instant::now()) {
            if let Some(v) = self.rx.recv_timeout(left).unwrap().get(key) {
                return v.clone();
            }
        }
        panic!("missing {key}")
    }
    pub fn wait(&self, key: &str) -> Value {
        for _ in 0..1000 {
            let event = self.rx.recv_timeout(LONG).unwrap();
            if let Some(v) = event.get(key) {
                return v.clone();
            }
        }
        panic!("missing {key}")
    }
}
impl Drop for Hub {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}

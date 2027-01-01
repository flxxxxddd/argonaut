//! Who reads aloud, as a process: the model needs a lot of memory, and that is free again when it has ended.
use std::{
    env,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

use crate::{voices, wire::*};

/// It reads for as long as there is one.
pub struct Speaker {
    /// lines on their way to it; a thread writes them, so nobody waits for a program that does not read
    to: mpsc::Sender<Order>,
    child: Option<Child>,
}
impl Speaker {
    /// Starts it. What it tells goes to `told`, on a thread of its own, until it says false.
    pub fn start(told: impl FnMut(Told) -> bool + Send + 'static) -> Result<Self, String> {
        let dir = voices::find().ok_or("the voice is not here yet")?;
        let mut cmd = Command::new(program()?);
        cmd.arg(dir);
        Self::run(cmd, told)
    }
    fn run(
        mut cmd: Command,
        mut told: impl FnMut(Told) -> bool + Send + 'static,
    ) -> Result<Self, String> {
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("reading aloud does not start: {e}"))?;
        let mut pipe: ChildStdin = child.stdin.take().expect("it is piped");
        let out = child.stdout.take().expect("it is piped");
        let (to, orders) = mpsc::channel::<Order>();
        thread::spawn(move || {
            for o in orders {
                let Ok(mut line) = serde_json::to_string(&o) else {
                    continue;
                };
                line.push('\n');
                if pipe.write_all(line.as_bytes()).is_err() {
                    break;
                }
            }
        });
        thread::spawn(move || {
            let mut quiet = false;
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let Ok(t) = serde_json::from_str::<Told>(&line) else {
                    continue;
                };
                match t {
                    Told::Loud(_) => {}
                    _ => quiet = matches!(t, Told::Quiet),
                }
                if !told(t) {
                    return;
                }
            }
            // it fell in the middle of something
            if !quiet {
                told(Told::Failed("reading aloud has stopped".into()));
            }
        });
        Ok(Self {
            to,
            child: Some(child),
        })
    }
    pub fn tell(&self, o: Order) {
        // one that has ended says so itself
        let _ = self.to.send(o);
    }
}
impl Drop for Speaker {
    /// It is silent at once, and gets a moment to end without a crack in the sound.
    fn drop(&mut self) {
        self.tell(Order::Hush);
        if let Some(mut c) = self.child.take() {
            thread::spawn(move || {
                for _ in 0..10 {
                    thread::sleep(Duration::from_millis(40));
                    if matches!(c.try_wait(), Ok(Some(_))) {
                        return;
                    }
                }
                let _ = c.kill();
                let _ = c.wait();
            });
        }
    }
}
/// The one that came with this program, or the one of the system.
fn program() -> Result<PathBuf, String> {
    const NAME: &str = "argonaut-speak";
    if let Some(p) = env::var_os("ARGONAUT_SPEAK") {
        return Ok(p.into());
    }
    let beside = env::current_exe()
        .map(|me| me.with_file_name(NAME))
        .ok()
        .filter(|w| w.is_file());
    beside
        .or_else(|| argonaut_platform::which(NAME))
        .ok_or(format!("{NAME} is missing"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sh(script: &str) -> (Speaker, mpsc::Receiver<Told>) {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", script]);
        let (tx, rx) = mpsc::channel();
        let s = Speaker::run(cmd, move |t| tx.send(t).is_ok()).unwrap();
        (s, rx)
    }
    const SOON: Duration = Duration::from_secs(5);

    #[test]
    fn it_hears_and_tells() {
        // it answers every line with a text, and what is no line of ours is passed over
        let (s, told) = sh(
            r#"read l; echo "noise"; echo '{"begins":{"id":7,"ms":20}}'; echo '"quiet"'; read l"#,
        );
        s.tell(Order::Pause(false));
        assert_eq!(told.recv_timeout(SOON), Ok(Told::Begins { id: 7, ms: 20 }));
        assert_eq!(told.recv_timeout(SOON), Ok(Told::Quiet));
        drop(s);
        // it has ended after all was read: that is no failure
        assert!(told.recv_timeout(SOON).is_err());
    }
    #[test]
    fn one_that_falls_is_noticed() {
        let (_s, told) = sh(r#"echo '{"begins":{"id":1,"ms":20}}'; exit 3"#);
        assert!(matches!(told.recv_timeout(SOON), Ok(Told::Begins { .. })));
        assert!(matches!(told.recv_timeout(SOON), Ok(Told::Failed(_))));
    }
    #[test]
    fn one_that_does_not_listen_is_ended() {
        let (s, told) = sh("trap '' TERM; while :; do sleep 1; done");
        drop(s);
        // the pipe is shut with the process, and only then does the other side end
        assert!(matches!(
            told.recv_timeout(Duration::from_secs(8)),
            Ok(Told::Failed(_))
        ));
    }
}

//! Whisper as a process. It needs a lot of memory for a moment, and when it falls nothing else falls with it.
use std::{
    env, fs,
    io::Read,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering},
    },
    thread,
};

use crate::{Sound, model};

/// Lets somebody else end it.
#[derive(Default)]
pub struct Stop(Mutex<Now>);
#[derive(Default)]
struct Now {
    over: bool,
    child: Option<Child>,
}
impl Stop {
    pub fn stop(&self) {
        let mut now = self.0.lock().unwrap_or_else(|e| e.into_inner());
        now.over = true;
        if let Some(c) = &mut now.child {
            let _ = c.kill();
        }
    }
    fn over(&self) -> bool {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).over
    }
}
/// The file goes in any case.
struct File(PathBuf);
impl Drop for File {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn place() -> PathBuf {
    static MANY: AtomicU32 = AtomicU32::new(0);
    // the folder of the session is only in memory
    let dir = env::var_os("XDG_RUNTIME_DIR").map_or_else(env::temp_dir, PathBuf::from);
    let n = MANY.fetch_add(1, Ordering::Relaxed);
    dir.join(format!("argonaut-dictation-{}-{n}.wav", std::process::id()))
}
/// What is said in it. `lang` is `ru` or `en`, empty when nobody knows; `names` are words that are likely.
pub fn hear(sound: &Sound, lang: &str, names: &str, stop: &Stop) -> Result<String, String> {
    if sound.dead() {
        return Err("the microphone gives no sound, it may be switched off".into());
    }
    if sound.silent() {
        return Err("nothing was heard".into());
    }
    let model = model::find().ok_or("the speech model is not here yet")?;
    let file = File(place());
    sound
        .write(&file.0)
        .map_err(|e| format!("the sound could not be kept: {e}"))?;
    let mut cmd = whisper()?;
    let lang = if lang.is_empty() { "auto" } else { lang };
    cmd.arg("-m").arg(model).arg("-f").arg(&file.0);
    let many = thread::available_parallelism().map_or(4, |n| n.get());
    cmd.args(["-l", lang, "-nt", "-np", "-t", &many.to_string()]);
    if !names.is_empty() {
        cmd.args(["--prompt", names]);
    }
    let text = run(cmd, stop)?;
    if text.is_empty() {
        return Err("nothing was heard".into());
    }
    Ok(text)
}
/// The one that came with this program, or the one of the system.
fn whisper() -> Result<Command, String> {
    let beside = env::current_exe()
        .map(|me| me.with_file_name("argonaut-whisper"))
        .ok()
        .filter(|w| w.is_file());
    beside
        .or_else(|| argonaut_platform::which("whisper-cli"))
        .map(Command::new)
        .ok_or("whisper-cli is missing".into())
}
fn run(mut cmd: Command, stop: &Stop) -> Result<String, String> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("whisper does not start: {e}"))?;
    let mut out = child.stdout.take().expect("it is piped");
    {
        let mut now = stop.0.lock().unwrap_or_else(|e| e.into_inner());
        if now.over {
            let _ = child.kill();
        }
        now.child = Some(child)
    }
    let mut text = vec![];
    let read = out.read_to_end(&mut text);
    let child = stop
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .child
        .take();
    let done = child.is_some_and(|mut c| c.wait().is_ok_and(|s| s.success()));
    if stop.over() {
        return Err("stopped".into());
    }
    if read.is_err() || !done {
        return Err("dictation did not work".into());
    }
    Ok(tidy(&String::from_utf8_lossy(&text)))
}
/// One line, without what it says about sounds that are no words.
fn tidy(text: &str) -> String {
    let words: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| {
            let bare = [('[', ']'), ('(', ')'), ('*', '*')];
            !bare
                .iter()
                .any(|(a, b)| l.len() > 1 && l.starts_with(*a) && l.ends_with(*b))
        })
        .flat_map(str::split_whitespace)
        .collect();
    words.join(" ")
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::Arc, time::Duration};

    #[test]
    fn the_words_are_one_line() {
        assert_eq!(
            tidy("\n Привет,  мир.\n Как дела? \n"),
            "Привет, мир. Как дела?"
        );
        assert_eq!(tidy("[BLANK_AUDIO]\n (music)\n"), "");
        assert_eq!(tidy(" call f(x)\n"), "call f(x)");
    }
    #[test]
    fn it_is_ended_from_outside() {
        let stop = Arc::new(Stop::default());
        let other = stop.clone();
        let t = thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            other.stop()
        });
        let mut cmd = Command::new("sleep");
        cmd.arg("20");
        assert_eq!(run(cmd, &stop), Err("stopped".into()));
        t.join().unwrap();
        // it was not wanted any more before it began
        let mut cmd = Command::new("sleep");
        cmd.arg("20");
        assert_eq!(run(cmd, &stop), Err("stopped".into()));
    }
    #[test]
    fn silence_is_not_asked_about() {
        let quiet = Sound {
            samples: vec![0.001; 16_000],
            rate: 16_000,
        };
        let said = hear(&quiet, "", "", &Stop::default());
        assert_eq!(said, Err("nothing was heard".into()));
    }
}

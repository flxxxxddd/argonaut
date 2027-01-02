//! A program that may not run for ever, together with everything it has started.
use std::{
    io::{self, Read, Write},
    os::unix::process::CommandExt,
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

use nix::{
    sys::signal::{Signal, killpg},
    unistd::Pid,
};

/// Run it to its end and take what it says. After `time` the whole group is stopped,
/// and the answer is an error of the kind `TimedOut`.
pub fn output(cmd: &mut Command, input: Option<&[u8]>, time: Duration) -> io::Result<Output> {
    let mut child = cmd
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()?;
    let group = Pid::from_raw(child.id() as i32);
    let read = |from: Option<Box<dyn Read + Send>>| {
        thread::spawn(move || {
            let mut all = vec![];
            if let Some(mut from) = from {
                let _ = from.read_to_end(&mut all);
            }
            all
        })
    };
    let out = read(child.stdout.take().map(|o| Box::new(o) as _));
    let err = read(child.stderr.take().map(|o| Box::new(o) as _));
    // It may stop reading at any time. That is its business, its code tells.
    let said = input.zip(child.stdin.take()).map(|(words, mut to)| {
        let words = words.to_vec();
        thread::spawn(move || {
            let _ = to.write_all(&words);
        })
    });
    let end = Instant::now() + time;
    let mut pause = Duration::from_millis(1);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= end {
            let _ = killpg(group, Signal::SIGKILL);
            child.wait()?;
            return Err(io::ErrorKind::TimedOut.into());
        }
        thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(20));
    };
    // Something left behind would keep the pipes open.
    let _ = killpg(group, Signal::SIGKILL);
    if let Some(said) = said {
        let _ = said.join();
    }
    let words = |t: thread::JoinHandle<Vec<u8>>| t.join().unwrap_or_default();
    Ok(Output {
        status,
        stdout: words(out),
        stderr: words(err),
    })
}

/// The end of a group that was started by us and is led by this process. It may put its things away first, but not for long.
pub fn end(group: i32) {
    let group = Pid::from_raw(group);
    if killpg(group, Signal::SIGTERM).is_ok() {
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(700));
            let _ = killpg(group, Signal::SIGKILL);
        });
    }
}

/// What to put before a command so that it ends in time even when this program is gone.
/// Empty where the system has nothing for it: then only the caller watches the clock.
pub fn words(seconds: u64) -> Vec<String> {
    if cfg!(target_os = "macos") {
        return vec![];
    }
    ["timeout", "--foreground", "-k", "5"]
        .map(String::from)
        .into_iter()
        .chain([seconds.to_string()])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_program_ends_with_all_it_has_started() {
        let mut fine = Command::new("sh");
        let got = output(
            fine.args(["-c", "echo a; echo b >&2; sleep 30 & exit 3"]),
            None,
            Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!(
            (got.status.code(), &got.stdout[..], &got.stderr[..]),
            (Some(3), &b"a\n"[..], &b"b\n"[..])
        );
        let big = vec![b'x'; 1 << 20];
        let echo = output(&mut Command::new("cat"), Some(&big), Duration::from_secs(5)).unwrap();
        assert_eq!(echo.stdout, big);
        let start = Instant::now();
        let slow = output(
            Command::new("sh").args(["-c", "sleep 30 | cat"]),
            None,
            Duration::from_millis(200),
        );
        assert_eq!(slow.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}

//! Commands of the owner's own lists: explicit argv, no shell, bounded in time and output.
use crate::{storage::Paths, *};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const MOST: usize = 24_000;
pub struct Done {
    /// None: it was stopped at the time limit or never started.
    pub code: Option<i32>,
    pub output: String,
    pub seconds: f64,
}
pub fn argv(v: &V) -> Result<Vec<String>, String> {
    let out: Vec<String> = list(v)
        .iter()
        .filter_map(|a| a.as_str().map(str::to_owned))
        .collect();
    if out.is_empty() || out.len() != list(v).len() || out.len() > 64 {
        return Err("A command is a list of 1 to 64 words".into());
    }
    if out[0].is_empty()
        || out
            .iter()
            .any(|a| a.len() > 4000 || a.chars().any(|c| c.is_control()))
    {
        return Err("The command has an empty name or invisible characters".into());
    }
    // Another user is never a matter of a list.
    if matches!(
        out[0].rsplit('/').next(),
        Some("sudo" | "su" | "doas" | "pkexec" | "run0")
    ) {
        return Err("Commands as root cannot be saved here".into());
    }
    Ok(out)
}
pub async fn run(_paths: &Paths, argv: &[String], dir: &Path, seconds: u64, input: &str) -> Done {
    let start = std::time::Instant::now();
    let fail = |text: String| Done {
        code: None,
        output: text,
        seconds: start.elapsed().as_secs_f64(),
    };
    if !dir.is_dir() {
        return fail("The working directory is no longer available".into());
    }
    let mut cmd = tokio::process::Command::new(&argv[0]);
    cmd.args(&argv[1..])
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true);
    tools::clean(&mut cmd);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return fail(format!("It could not be started: {e}")),
    };
    // Dropped with this future: a stopped check leaves no process behind.
    let group = tools::Group(child.id());
    let mut stdin = child.stdin.take().unwrap();
    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let work = async {
        let _ = stdin.write_all(input.as_bytes()).await;
        drop(stdin);
        let (a, b) = tokio::join!(tail(&mut out), tail(&mut err));
        (child.wait().await, a, b)
    };
    let result = tokio::time::timeout(Duration::from_secs(seconds), work).await;
    drop(group);
    match result {
        Err(_) => fail(format!("Stopped after {seconds} seconds")),
        Ok((status, a, b)) => Done {
            code: status.ok().map(|s| s.code().unwrap_or(-1)),
            output: [a, b]
                .iter()
                .map(|t| t.trim())
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join("\n"),
            seconds: start.elapsed().as_secs_f64(),
        },
    }
}
/// The end of an output says what went wrong; the start is dropped first.
async fn tail(from: &mut (impl AsyncReadExt + Unpin)) -> String {
    let mut keep: Vec<u8> = vec![];
    let mut buf = [0; 8192];
    let mut cut = false;
    while let Ok(n) = from.read(&mut buf).await {
        if n == 0 {
            break;
        }
        keep.extend_from_slice(&buf[..n]);
        if keep.len() > 2 * MOST {
            keep.drain(..keep.len() - MOST);
            cut = true
        }
    }
    if keep.len() > MOST {
        keep.drain(..keep.len() - MOST);
        cut = true
    }
    let text = String::from_utf8_lossy(&keep);
    if cut {
        format!("[... the start is cut ...]\n{text}")
    } else {
        text.into_owned()
    }
}

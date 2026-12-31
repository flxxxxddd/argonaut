//! A quiet notice. It can offer one button, and only where the system has them.
use std::process::{Command, Output};

/// The program that shows it. On Linux it lives until the notice is gone.
pub fn show(title: &str, text: &str, button: &str) -> Command {
    if cfg!(target_os = "macos") {
        // The words are arguments, never a part of the script.
        let mut cmd = Command::new("/usr/bin/osascript");
        cmd.args([
            "-e",
            "on run argv",
            "-e",
            "display notification (item 2 of argv) with title (item 1 of argv)",
            "-e",
            "end run",
            "--",
            title,
            text,
        ]);
        cmd
    } else {
        let mut cmd = Command::new("notify-send");
        cmd.args(["-a", title, "-h", "boolean:suppress-sound:true"])
            .args(["-A", &format!("open={button}"), "--", title, text]);
        cmd
    }
}
/// Whether the button was pressed.
pub fn pressed(out: &Output) -> bool {
    cfg!(not(target_os = "macos")) && out.stdout.starts_with(b"open")
}

//! Programs of the desktop: the clipboard, a picture of the screen, small pictures.
use std::{path::Path, process::Command};

const MAC: bool = cfg!(target_os = "macos");

/// Prints what the clipboard holds: a line for each kind.
pub fn clip_kinds() -> Command {
    if MAC {
        let mut cmd = Command::new("/usr/bin/osascript");
        // `«class PNGf»` in the answer means a picture.
        cmd.args([
            "-e",
            "set all to \"\"",
            "-e",
            "repeat with one in (clipboard info)",
            "-e",
            "set kind to (item 1 of one) as string",
            "-e",
            "if kind contains \"PNGf\" or kind contains \"PNG\" then set all to all & \"image/png\" & linefeed",
            "-e",
            "if kind contains \"string\" or kind contains \"utf8\" then set all to all & \"text/plain\" & linefeed",
            "-e",
            "end repeat",
            "-e",
            "all",
        ]);
        cmd
    } else {
        let mut cmd = Command::new("wl-paste");
        cmd.arg("-l");
        cmd
    }
}
/// Prints the files of the clipboard as `file://` addresses, one in a line.
pub fn clip_files() -> Command {
    let mut cmd = Command::new("wl-paste");
    cmd.args(["-n", "-t", "text/uri-list"]);
    cmd
}
/// Prints the text of a pdf.
pub fn pdf_text(from: &Path) -> Command {
    let mut cmd = Command::new("pdftotext");
    cmd.arg("-layout").arg(from).arg("-");
    cmd
}
/// Prints the warnings and errors of the last hour.
pub fn logs() -> Command {
    if MAC {
        let mut cmd = Command::new("/usr/bin/log");
        cmd.args(["show", "--last", "1h", "--style", "compact"])
            .args([
                "--predicate",
                "messageType == error OR messageType == fault",
            ]);
        cmd
    } else {
        let mut cmd = Command::new("journalctl");
        cmd.args([
            "-p",
            "warning",
            "--since",
            "-1h",
            "--no-pager",
            "-o",
            "short",
        ]);
        cmd
    }
}
/// Prints the text of the clipboard.
pub fn clip_text() -> Command {
    if MAC {
        Command::new("/usr/bin/pbpaste")
    } else {
        let mut cmd = Command::new("wl-paste");
        cmd.args(["-n", "-t", "text"]);
        cmd
    }
}
/// Writes a picture of the clipboard to its standard output.
pub fn clip_picture(kind: &str) -> Command {
    if MAC {
        let mut cmd = Command::new("/bin/sh");
        // osascript can only print it as hex between «data PNGf and ».
        cmd.args([
            "-c",
            "/usr/bin/osascript -e 'the clipboard as «class PNGf»' | /usr/bin/sed 's/^.data PNGf//; s/.$//' | /usr/bin/xxd -r -p",
        ]);
        cmd
    } else {
        let mut cmd = Command::new("wl-paste");
        cmd.args(["-t", kind]);
        cmd
    }
}
/// A picture of all screens into a png.
pub fn screenshot(to: &Path) -> Command {
    let mut cmd = Command::new(if MAC {
        "/usr/sbin/screencapture"
    } else {
        "grim"
    });
    if MAC {
        cmd.args(["-x", "-t", "png"]);
    }
    cmd.arg(to);
    cmd
}
/// Any picture as a jpeg that is at most 2400 wide and high.
pub fn jpeg(from: &Path, to: &Path) -> Command {
    if MAC {
        let mut cmd = Command::new("/usr/bin/sips");
        cmd.args(["-s", "format", "jpeg", "-s", "formatOptions", "88"])
            .args(["-Z", "2400"])
            .arg(from)
            .arg("--out")
            .arg(to);
        cmd
    } else {
        let mut cmd = Command::new("magick");
        cmd.arg(format!("{}[0]", from.display()))
            .args(["-background", "white", "-flatten"])
            .args(["-resize", "2400x2400>", "-quality", "88"])
            .arg(to);
        cmd
    }
}
/// What the program can use when it is there: its name, what for, and whether it cannot do without.
pub fn wanted() -> &'static [(&'static str, &'static str, bool)] {
    if MAC {
        &[
            ("bash", "commands", true),
            ("git", "changes of a project and helpers", false),
            (
                "pdftotext",
                "pdf files for servers without pdf support",
                false,
            ),
            ("xvii", "the xvii platform", false),
        ]
    } else {
        &[
            ("bash", "commands", true),
            ("timeout", "the time limit of commands", true),
            ("pkexec", "commands as root", false),
            ("wl-paste", "the clipboard", false),
            ("grim", "screenshots", false),
            ("magick", "large pictures", false),
            (
                "pdftotext",
                "pdf files for servers without pdf support",
                false,
            ),
            ("xvii", "the xvii platform", false),
        ]
    }
}

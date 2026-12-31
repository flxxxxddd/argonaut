//! Programs of the desktop: the clipboard, a picture of the screen, small pictures.
use std::{path::Path, process::Command};

const MAC: bool = cfg!(target_os = "macos");
/// The Finder names a file by a number of its own, so each is asked for its path.
const FILES: &str = r#"ObjC.import("AppKit");
const all = ObjC.unwrap($.NSPasteboard.generalPasteboard.pasteboardItems) || [];
all.map(one => one.stringForType("public.file-url")).filter(url => !url.isNil())
    .map(url => $.NSURL.URLWithString(url).filePathURL).filter(url => !url.isNil())
    .map(url => ObjC.unwrap(url.absoluteString)).join("\n")"#;
const PDF: &str = r#"function run(argv) {
    ObjC.import("Quartz");
    const pdf = $.PDFDocument.alloc.initWithURL($.NSURL.fileURLWithPath(argv[0]));
    return pdf.isNil() ? "" : ObjC.unwrap(pdf.string) || "";
}"#;
/// sips makes small pictures larger as well when it is only told the size.
const JPEG: &str = r#"from=$1 to=$2; shift 2
size=$(/usr/bin/sips -g pixelWidth -g pixelHeight "$from" | /usr/bin/awk '$1 ~ /^pixel/ && $2 > max { max = $2 } END { print max + 0 }')
if [ "$size" -gt 2400 ]; then set -- -Z 2400; fi
exec /usr/bin/sips -s format jpeg -s formatOptions 88 "$@" "$from" --out "$to""#;

fn script(text: &str) -> Command {
    let mut cmd = Command::new("/usr/bin/osascript");
    cmd.args(["-l", "JavaScript", "-e", text]);
    cmd
}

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
            "if kind contains \"furl\" then set all to all & \"text/uri-list\" & linefeed",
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
    if MAC {
        return script(FILES);
    }
    let mut cmd = Command::new("wl-paste");
    cmd.args(["-n", "-t", "text/uri-list"]);
    cmd
}
/// Prints the text of a pdf.
pub fn pdf_text(from: &Path) -> Command {
    if MAC {
        let mut cmd = script(PDF);
        cmd.arg(from);
        return cmd;
    }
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
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", JPEG, "sh"]).arg(from).arg(to);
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

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_pdf_is_read_without_other_programs() {
        let dir = tempfile::tempdir().unwrap();
        let (words, pdf) = (dir.path().join("a.txt"), dir.path().join("a b.pdf"));
        fs::write(&words, "Argonaut").unwrap();
        // the printing system makes one
        let made = Command::new("/usr/sbin/cupsfilter")
            .arg(&words)
            .output()
            .unwrap();
        fs::write(&pdf, made.stdout).unwrap();
        let out = pdf_text(&pdf).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "Argonaut");
        let none = pdf_text(&words).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&none.stdout).trim(), "");
    }
    /// It writes to the clipboard of whoever runs it, so only CI asks for it.
    #[test]
    #[ignore = "takes the place of what is in the clipboard"]
    fn files_and_pictures_come_from_the_clipboard() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().canonicalize().unwrap();
        let (a, b) = (folder.join("a b.txt"), folder.join("c.txt"));
        for at in [&a, &b] {
            fs::write(at, "x").unwrap()
        }
        let copy = "function run(argv) { ObjC.import('AppKit'); const all = $.NSPasteboard.generalPasteboard; all.clearContents; all.writeObjects($(argv.map(a => $.NSURL.fileURLWithPath(a).fileReferenceURL))) }";
        assert!(script(copy).args([&a, &b]).status().unwrap().success());
        let say = |mut cmd: Command| {
            String::from_utf8_lossy(&cmd.output().unwrap().stdout)
                .trim()
                .to_owned()
        };
        assert!(say(clip_kinds()).contains("text/uri-list"));
        let urls = [&a, &b].map(|p| format!("file://{}", p.display()).replace(' ', "%20"));
        assert_eq!(say(clip_files()), urls.join("\n"));
    }
}

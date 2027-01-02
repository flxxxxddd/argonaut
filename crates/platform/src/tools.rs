//! Programs of the desktop: the clipboard, a picture of the screen, small pictures.
use crate::which;
use std::{path::Path, process::Command};

const MAC: bool = cfg!(target_os = "macos");
/// Asks the clipboard of a Mac without a program between. With a name as its argument it asks another one, for tests.
fn board(what: &str) -> Command {
    script(&format!(
        r#"function run(argv) {{
    ObjC.import("AppKit");
    const board = argv[0] ? $.NSPasteboard.pasteboardWithName(argv[0]) : $.NSPasteboard.generalPasteboard;
    {what}
}}"#
    ))
}
const KINDS: &str = r#"const has = kind => (ObjC.deepUnwrap(board.types) || []).includes(kind);
    return [
        has("public.file-url") && "text/uri-list",
        (has("public.png") || has("public.tiff")) && "image/png",
        has("public.utf8-plain-text") && "text/plain",
    ].filter(kind => kind).join("\n");"#;
/// The Finder names a file by a number of its own, so each is asked for its path.
const FILES: &str = r#"return (ObjC.unwrap(board.pasteboardItems) || [])
        .map(one => one.stringForType("public.file-url")).filter(url => !url.isNil())
        .map(url => $.NSURL.URLWithString(url).filePathURL).filter(url => !url.isNil())
        .map(url => ObjC.unwrap(url.absoluteString)).join("\n");"#;
/// `pbpaste` makes question marks of everything but English when nobody has told it the language, and a program
/// that was not started from a terminal has none.
const TEXT: &str = r#"return ObjC.unwrap(board.stringForType("public.utf8-plain-text")) || "";"#;
const PICTURE: &str = r#"let data = board.dataForType("public.png");
    if (data.isNil()) {
        const tiff = board.dataForType("public.tiff");
        if (tiff.isNil()) throw Error("no picture");
        data = $.NSBitmapImageRep.imageRepWithData(tiff).representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $());
    }
    $.NSFileHandle.fileHandleWithStandardOutput.writeData(data);"#;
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

/// grim does not work on GNOME and KDE, which have programs of their own for it. One that fails leaves no file, or an
/// empty one.
const SHOT: &str = r#"grim "$1" && exit
spectacle -b -n -f -o "$1" && [ -s "$1" ] && exit
gnome-screenshot -f "$1" && [ -s "$1" ]"#;

fn script(text: &str) -> Command {
    let mut cmd = Command::new("/usr/bin/osascript");
    cmd.args(["-l", "JavaScript", "-e", text]);
    cmd
}

/// Asks the clipboard of Linux with `wayland`, or with xclip where there is no Wayland. Its kinds are called alike.
fn ask(wayland: &[&str], kind: &str) -> Command {
    let set = |name| std::env::var_os(name).is_some_and(|d| !d.is_empty());
    let old = !set("WAYLAND_DISPLAY") && set("DISPLAY") && which("xclip").is_some();
    let mut cmd = Command::new(if old { "xclip" } else { "wl-paste" });
    if old {
        cmd.args(["-selection", "clipboard", "-o", "-t", kind]);
    } else {
        cmd.args(wayland);
    }
    cmd
}
/// Prints what the clipboard holds: a line for each kind.
pub fn clip_kinds() -> Command {
    if MAC {
        return board(KINDS);
    }
    ask(&["-l"], "TARGETS")
}
/// Prints the files of the clipboard as `file://` addresses, one in a line.
pub fn clip_files() -> Command {
    if MAC {
        return board(FILES);
    }
    ask(&["-n", "-t", "text/uri-list"], "text/uri-list")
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
        return board(TEXT);
    }
    ask(&["-n", "-t", "text"], "UTF8_STRING")
}
/// Writes a picture of the clipboard to its standard output.
pub fn clip_picture(kind: &str) -> Command {
    if MAC {
        return board(PICTURE);
    }
    ask(&["-t", kind], kind)
}
/// A picture of all screens into a png.
pub fn screenshot(to: &Path) -> Command {
    if MAC {
        let mut cmd = Command::new("/usr/sbin/screencapture");
        cmd.args(["-x", "-t", "png"]).arg(to);
        return cmd;
    }
    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-c", SHOT, "sh"]).arg(to);
    cmd
}
/// ImageMagick before its version 7 is called otherwise. Ubuntu 24.04 still has that one.
fn magick() -> &'static str {
    match (which("magick"), which("convert")) {
        (None, Some(_)) => "convert",
        _ => "magick",
    }
}
/// Any picture as a jpeg that is at most 2400 wide and high.
pub fn jpeg(from: &Path, to: &Path) -> Command {
    if MAC {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", JPEG, "sh"]).arg(from).arg(to);
        cmd
    } else {
        let mut cmd = Command::new(magick());
        cmd.arg(format!("{}[0]", from.display()))
            .args(["-background", "white", "-flatten"])
            .args(["-resize", "2400x2400>", "-quality", "88"])
            .arg(to);
        cmd
    }
}
/// Whether one of `wanted` is there, under any of its names.
pub fn there(tool: &str) -> bool {
    which(if tool == "magick" { magick() } else { tool }).is_some()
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
    /// On a clipboard of its own, so that of whoever runs it stays as it is.
    #[test]
    fn the_clipboard_gives_files_pictures_and_words() {
        let name = format!("argonaut-{}", std::process::id());
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().canonicalize().unwrap();
        let (a, b) = (folder.join("a b.txt"), folder.join("c.txt"));
        for at in [&a, &b] {
            fs::write(at, "x").unwrap()
        }
        let fill = |how: &str| {
            let how = format!("board.clearContents; {how}");
            let args = [name.as_str(), a.to_str().unwrap(), b.to_str().unwrap()];
            assert!(board(&how).args(args).status().unwrap().success());
        };
        let ask = |mut cmd: Command| cmd.arg(&name).env_clear().output().unwrap();
        let say = |cmd| String::from_utf8_lossy(&ask(cmd).stdout).trim().to_owned();

        // as the Finder does it
        fill(
            "board.writeObjects($(argv.slice(1).map(a => $.NSURL.fileURLWithPath(a).fileReferenceURL)));",
        );
        assert!(say(clip_kinds()).contains("text/uri-list"));
        let urls = [&a, &b].map(|p| format!("file://{}", p.display()).replace(' ', "%20"));
        assert_eq!(say(clip_files()), urls.join("\n"));
        assert!(!ask(clip_picture("image/png")).status.success());

        fill("board.setStringForType('Привет, буфер', 'public.utf8-plain-text');");
        assert_eq!(say(clip_kinds()), "text/plain");
        assert_eq!(say(clip_text()), "Привет, буфер");

        // many programs give only this kind
        fill(
            "board.setDataForType($.NSImage.imageNamed('NSFolder').TIFFRepresentation, 'public.tiff');",
        );
        assert_eq!(say(clip_kinds()), "image/png");
        assert!(
            ask(clip_picture("image/png"))
                .stdout
                .starts_with(b"\x89PNG")
        );
        fill("board.releaseGlobally;");
    }
}

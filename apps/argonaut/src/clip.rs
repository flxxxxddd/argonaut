//! What another program has put in the clipboard. The window reads it by itself: the engine would need a program for
//! that, and as a service it may not even know the screen.
use argonaut_client::protocol::Text;
use argonaut_platform::dirs::Dirs;
use gpui::{App, ClipboardEntry, ClipboardItem, Global, Image};
use std::{
    fs::{DirBuilder, OpenOptions},
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

#[derive(Debug, PartialEq)]
pub enum Clip {
    Files(Vec<Text>),
    Words(String),
    /// Names of files that are there. Whether the files were copied or their names is not told to a window.
    Names,
    Nothing,
}
/// The picture that was there the last time, and its file: it is asked for more than once.
#[derive(Default)]
struct Kept(Option<(u64, PathBuf)>);
impl Global for Kept {}

pub fn read(cx: &mut App) -> Clip {
    let Some(item) = cx.read_from_clipboard() else {
        return Clip::Nothing;
    };
    sorted(&item, |picture| {
        let was = cx.default_global::<Kept>().0.clone();
        if let Some((id, at)) = was
            && id == picture.id
            && at.is_file()
        {
            return Some(at);
        }
        let at = keep(&Dirs::discover().ok()?.state.join("made"), picture).ok()?;
        cx.set_global(Kept(Some((picture.id, at.clone()))));
        Some(at)
    })
}
fn sorted(item: &ClipboardItem, mut keep: impl FnMut(&Image) -> Option<PathBuf>) -> Clip {
    let name = |p: &Path| p.to_str().map(Text::from);
    let mut files = vec![];
    for one in item.entries() {
        match one {
            ClipboardEntry::ExternalPaths(all) => files.extend(
                all.paths()
                    .iter()
                    .filter(|p| p.is_file())
                    .filter_map(|p| name(p)),
            ),
            ClipboardEntry::Image(i) if files.is_empty() && !i.bytes.is_empty() => {
                files.extend(keep(i).as_deref().and_then(name))
            }
            _ => {}
        }
    }
    if !files.is_empty() {
        return Clip::Files(files);
    }
    let Some(text) = item.text().filter(|t| !t.is_empty()) else {
        return Clip::Nothing;
    };
    let lines = || text.lines().map(str::trim).filter(|l| !l.is_empty());
    let urls: Option<Vec<Text>> = lines()
        .map(|l| address(l).filter(|p| p.is_file()).as_deref().and_then(name))
        .collect();
    match urls {
        Some(all) if !all.is_empty() => Clip::Files(all),
        _ if lines().count() > 0
            && lines().all(|l| l.starts_with('/') && Path::new(l).is_file()) =>
        {
            Clip::Names
        }
        _ => Clip::Words(text.replace("\r\n", "\n")),
    }
}
/// A picture goes into the clipboard. On Linux the window can only put words there, so a program does it that most have.
pub fn picture(at: &Path, cx: &mut App) {
    #[cfg(target_os = "linux")]
    {
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|d| !d.is_empty());
        let png = at.extension().is_some_and(|e| e == "png");
        let kind = if png { "image/png" } else { "image/jpeg" };
        let (name, args): (_, &[&str]) = match wayland {
            true => ("wl-copy", &["--type", kind]),
            false => ("xclip", &["-selection", "clipboard", "-t", kind, "-i"]),
        };
        let done = argonaut_platform::which(name).and_then(|p| {
            let mut run = std::process::Command::new(p);
            run.args(args).stdin(std::fs::File::open(at).ok()?);
            run.stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            let mut child = run.spawn().ok()?;
            // it ends by itself, and nobody waits for it in the window
            std::thread::spawn(move || child.wait());
            Some(())
        });
        if done.is_none() {
            cx.write_to_clipboard(ClipboardItem::new_string(at.display().to_string()))
        }
    }
    #[cfg(not(target_os = "linux"))]
    if let Ok(data) = std::fs::read(at) {
        let png = at.extension().is_some_and(|e| e == "png");
        let kind = if png {
            gpui::ImageFormat::Png
        } else {
            gpui::ImageFormat::Jpeg
        };
        cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(kind, data)))
    }
}
/// The path of a `file://` address.
fn address(url: &str) -> Option<PathBuf> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    let path = url.strip_prefix("file://")?;
    let path = &path[path.find('/')?..];
    let (mut out, mut rest) = (vec![], path.as_bytes());
    while let [b, more @ ..] = rest {
        rest = more;
        let code = (*b == b'%').then(|| {
            let two = std::str::from_utf8(more.get(..2)?).ok()?;
            u8::from_str_radix(two, 16).ok()
        });
        match code {
            Some(c) => {
                out.push(c?);
                rest = &more[2..]
            }
            None => out.push(*b),
        }
    }
    Some(OsString::from_vec(out).into())
}
/// Nobody else reads it, and its name says later that it was made here.
fn keep(folder: &Path, picture: &Image) -> std::io::Result<PathBuf> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)?;
    let kind = picture.format.mime_type();
    let ext = kind.split('/').nth(1).unwrap_or("png");
    let ext = ext
        .split('+')
        .next()
        .unwrap_or(ext)
        .trim_start_matches("x-");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_micros() as u64);
    let mark = (picture.id ^ now.rotate_left(20)) & 0xffff_ffff_ffff;
    let at = folder.join(format!("{mark:012x}-picture.{ext}"));
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&at)?
        .write_all(&picture.bytes)?;
    Ok(at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use gpui::{ExternalPaths, ImageFormat};

    fn item(entries: Vec<ClipboardEntry>) -> ClipboardItem {
        ClipboardItem { entries }
    }
    fn words(t: &str) -> ClipboardItem {
        ClipboardItem::new_string(t.into())
    }
    fn folder(name: &str) -> PathBuf {
        let at = std::env::temp_dir().join(format!("argonaut-clip-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&at).unwrap();
        at
    }

    #[test]
    fn words_stay_words_and_files_are_known_by_their_address() {
        let at = folder("files");
        let file = at.join("a b.txt");
        std::fs::write(&file, "x").unwrap();
        let (path, none) = (file.to_str().unwrap(), |_: &Image| None);
        let url = format!("file://{}", path.replace(' ', "%20"));

        assert_eq!(sorted(&words("a\r\nb"), none), Clip::Words("a\nb".into()));
        assert_eq!(
            sorted(&words(&format!("{url}\r\n")), none),
            Clip::Files(vec![path.into()])
        );
        // a name alone may be meant as a word
        assert_eq!(sorted(&words(path), none), Clip::Names);
        for other in [
            "file:///not/there".to_owned(),
            format!("{url}\nand more"),
            format!("{path}\nand more"),
            "/not/there".into(),
            "file://%zz".into(),
        ] {
            assert_eq!(sorted(&words(&other), none), Clip::Words(other));
        }
        assert_eq!(sorted(&words(""), none), Clip::Nothing);
        // what a Mac gives: the files, and their names as words
        let both = item(vec![
            ClipboardEntry::ExternalPaths(ExternalPaths(vec![file.clone()].into())),
            ClipboardEntry::String(gpui::ClipboardString::new("a b.txt".into())),
        ]);
        assert_eq!(sorted(&both, none), Clip::Files(vec![path.into()]));
        std::fs::remove_dir_all(at).unwrap()
    }
    #[test]
    fn a_picture_becomes_a_file_of_its_own() {
        use std::os::unix::fs::PermissionsExt;
        let at = folder("picture");
        let picture = Image::from_bytes(ImageFormat::Svg, b"<svg/>".to_vec());
        let one = item(vec![ClipboardEntry::Image(picture)]);
        let Clip::Files(files) = sorted(&one, |p| keep(&at.join("made"), p).ok()) else {
            panic!("no file")
        };
        let made = Path::new(&*files[0]);
        let name = made.file_name().unwrap().to_str().unwrap();
        assert!(name.len() == 24 && name.ends_with("-picture.svg"), "{name}");
        assert_eq!(std::fs::read(made).unwrap(), b"<svg/>");
        assert_eq!(made.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::remove_dir_all(at).unwrap()
    }
}

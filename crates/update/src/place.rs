//! Where this program stands, and how a new one gets there. Two ways are known:
//!
//! - on Linux a folder with `versions/0.1.0`, and `current` that points at one of them
//! - on macOS the bundle `Argonaut.app`
//!
//! All others are left alone: they belong to a package manager, or to someone who builds it.
use std::{
    fs, io,
    os::unix::fs::{MetadataExt, PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use argonaut_fetch::{self as fetch, Item};

use crate::New;

const PROGRAM: &str = "argonaut";
const BUNDLE: &str = "Argonaut.app";
const INSIDE: &str = "Contents/MacOS";

#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// the folder that has `current` in it
    Versions(PathBuf),
    /// the bundle itself
    Bundle(PathBuf),
}
/// Why it does not renew itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// it came in another way, and is renewed in that way
    Others,
    /// a Mac runs a bundle that was not moved since it was loaded from a place of its own, read only
    Unmoved,
    /// it is there for all users
    Closed,
}
/// A new version that lies beside this one and has shown that it starts.
#[derive(Debug, PartialEq)]
pub struct Ready {
    place: Place,
    pub version: String,
    from: PathBuf,
}

impl Place {
    /// `program` is this one.
    pub fn of(program: &Path) -> Result<Place, Why> {
        let program = fs::canonicalize(program).map_err(|_| Why::Others)?;
        let up = |n: usize| program.ancestors().nth(n);
        let place = if let Some(bundle) = up(3).filter(|b| program.starts_with(b.join(INSIDE)))
            && bundle.extension().is_some_and(|e| e == "app")
        {
            if program
                .components()
                .any(|c| c.as_os_str() == "AppTranslocation")
            {
                return Err(Why::Unmoved);
            }
            Place::Bundle(bundle.into())
        } else {
            let root = up(3).filter(|r| program.starts_with(r.join("versions")));
            let root = root.ok_or(Why::Others)?;
            if !root.join("current").is_symlink() {
                return Err(Why::Others);
            }
            Place::Versions(root.into())
        };
        match place.open() {
            true => Ok(place),
            false => Err(Why::Closed),
        }
    }
    /// Whether we may change it.
    fn open(&self) -> bool {
        let own = |at: &Path| {
            let made = at.join(format!(".argonaut-{}", std::process::id()));
            fs::create_dir(&made)
                .and_then(|_| fs::remove_dir(&made))
                .is_ok()
        };
        match self {
            Place::Versions(root) => own(root) && own(&root.join("versions")),
            Place::Bundle(b) => own(b) && b.parent().is_some_and(own),
        }
    }
    /// The folder of the programs, under a name that is the same for all versions.
    pub fn programs(&self) -> PathBuf {
        match self {
            Place::Versions(root) => root.join("current"),
            Place::Bundle(b) => b.join(INSIDE),
        }
    }
    /// What is started: the program, on a Mac the bundle as a whole.
    pub fn start(&self) -> PathBuf {
        match self {
            Place::Versions(_) => self.programs().join(PROGRAM),
            Place::Bundle(b) => b.clone(),
        }
    }
    /// Beside it, so that a new one can be moved in at once.
    fn desk(&self) -> PathBuf {
        match self {
            Place::Versions(root) => root.join("new"),
            Place::Bundle(b) => b.with_file_name(".argonaut-new"),
        }
    }
    /// Loads a version and tries whether it starts here. What runs is not touched.
    pub fn bring(&self, new: &New, on: impl FnMut(f32) -> bool) -> Result<Ready, String> {
        let desk = self.desk();
        let archive = desk.join(format!("{PROGRAM}-{}.tar.gz", new.version));
        let from = desk.join(&new.version);
        // parts of other versions are of no use any more
        for old in fs::read_dir(&desk).into_iter().flatten().flatten() {
            if !old.file_name().to_string_lossy().contains(&new.version) {
                sweep(&old.path())
            }
        }
        sweep(&from);
        let item = Item {
            url: &new.archive.url,
            bytes: new.archive.bytes,
            hash: &new.archive.sha256,
        };
        fetch::load(&item, &archive, on)?;
        let done = unpack(&archive, &from).and_then(|_| {
            let ready = Ready {
                place: self.clone(),
                version: new.version.clone(),
                from: from.clone(),
            };
            ready.starts().map(|_| ready)
        });
        sweep(&archive);
        if done.is_err() {
            sweep(&from)
        }
        done
    }
}
impl Ready {
    fn inside(&self) -> PathBuf {
        match self.place {
            Place::Versions(_) => self.from.clone(),
            Place::Bundle(_) => self.from.join(BUNDLE),
        }
    }
    /// It may need a newer system than this one.
    fn starts(&self) -> Result<(), String> {
        let program = match self.place {
            Place::Versions(_) => self.inside(),
            Place::Bundle(_) => self.inside().join(INSIDE),
        }
        .join(PROGRAM);
        let out = Command::new(program)
            .arg("--version")
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("the new version does not start: {e}"))?;
        let said = String::from_utf8_lossy(&out.stdout);
        if said.trim() == format!("{PROGRAM} {}", self.version) {
            return Ok(());
        }
        let why = String::from_utf8_lossy(&out.stderr);
        let why = why.lines().next().unwrap_or("it says another name").trim();
        Err(format!("the new version does not start: {why}"))
    }
    /// Now it is the one that is started next.
    pub fn put(self) -> io::Result<()> {
        match &self.place {
            Place::Versions(root) => {
                let to = root.join("versions").join(&self.version);
                sweep(&to);
                fs::rename(self.inside(), &to)?;
                let old = fs::read_link(root.join("current")).unwrap_or_default();
                let next = root.join("current.new");
                sweep(&next);
                symlink(Path::new("versions").join(&self.version), &next)?;
                fs::rename(&next, root.join("current"))?;
                // the one before stays, someone may want to go back to it
                let keep = [Some(self.version.as_ref()), old.file_name()];
                for v in fs::read_dir(root.join("versions"))?.flatten() {
                    if !keep.contains(&Some(v.file_name().as_os_str())) {
                        sweep(&v.path())
                    }
                }
            }
            Place::Bundle(bundle) => {
                let old = self.place.desk().join("old.app");
                sweep(&old);
                fs::rename(bundle, &old)?;
                if let Err(e) = fs::rename(self.inside(), bundle) {
                    fs::rename(&old, bundle)?;
                    return Err(e);
                }
            }
        }
        sweep(&self.place.desk());
        Ok(())
    }
}
/// The sum of the archive was right, so it is what we have packed.
fn unpack(archive: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|e| e.to_string())?;
    let out = Command::new("tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(to)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("tar does not start: {e}"))?;
    match out.status.success() {
        true => Ok(()),
        false => Err(String::from_utf8_lossy(&out.stderr).trim().to_owned()),
    }
}
/// A file, a link or a folder with all in it. What can not go now goes the next time.
fn sweep(at: &Path) {
    match fs::symlink_metadata(at) {
        Ok(m) if m.is_dir() => {
            // someone may have made it read only
            fs::set_permissions(at, fs::Permissions::from_mode(m.mode() | 0o700)).ok();
            fs::remove_dir_all(at).ok()
        }
        Ok(_) => fs::remove_file(at).ok(),
        Err(_) => None,
    };
}

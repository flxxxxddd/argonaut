//! One window for one user. Who starts it again brings the first one to the front, and can give it words to begin with.
use std::{
    fs,
    io::{self, Read, Write},
    net::Shutdown,
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::Path,
    thread,
    time::Duration,
};

/// No more words are taken from another start.
const MOST: u64 = 1 << 20;

pub enum Turn {
    /// this is the first one, and it hears what later ones say
    First(async_channel::Receiver<String>),
    /// there is one already, and it knows
    Told,
}
/// `dir` is only for this user.
pub fn take(dir: &Path, words: &str) -> io::Result<Turn> {
    let at = dir.join("window.sock");
    if let Ok(mut to) = UnixStream::connect(&at) {
        if !argonaut_platform::user::same(&to) {
            return Err(io::Error::other("the window belongs to someone else"));
        }
        to.write_all(words.as_bytes())?;
        to.shutdown(Shutdown::Write)?;
        return Ok(Turn::Told);
    }
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    // nobody answers there: it was left behind
    match fs::remove_file(&at) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let door = UnixListener::bind(&at)?;
    fs::set_permissions(&at, fs::Permissions::from_mode(0o600))?;
    let (tell, hear) = async_channel::unbounded();
    thread::spawn(move || {
        for from in door.incoming().flatten() {
            if !argonaut_platform::user::same(&from) {
                continue;
            }
            let _ = from.set_read_timeout(Some(Duration::from_secs(2)));
            let mut words = String::new();
            let read = from.take(MOST).read_to_string(&mut words);
            if read.is_ok() && tell.send_blocking(words).is_err() {
                break;
            }
        }
    });
    Ok(Turn::First(hear))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_second_one_tells_the_first() {
        let dir = std::env::temp_dir().join(format!("argonaut-single-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        // one that fell left this
        drop(UnixListener::bind(dir.join("window.sock")).unwrap());
        let Turn::First(hear) = take(&dir, "").unwrap() else {
            panic!("nobody is there yet")
        };
        assert!(matches!(take(&dir, "что нового?").unwrap(), Turn::Told));
        assert_eq!(hear.recv_blocking().unwrap(), "что нового?");
        fs::remove_dir_all(dir).unwrap()
    }
}

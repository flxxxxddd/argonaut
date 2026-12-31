//! The local socket of a detached agent, and the bridge from standard input to it.
use crate::{protocol::Hub, *};
use std::{
    io::{self, BufReader, Write},
    os::unix::{
        fs::{MetadataExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

const WINDOWS: usize = 16;
pub fn socket() -> Option<PathBuf> {
    let dirs = argonaut_platform::dirs::Dirs::discover().ok()?;
    Some(dirs.run?.join("agent.sock"))
}
fn same_user(s: &UnixStream) -> bool {
    argonaut_platform::user::same(s)
}
/// The writer lock is held already: a socket that is still there belongs to nobody.
pub fn listen() -> io::Result<UnixListener> {
    let path = socket().ok_or_else(|| io::Error::other("there is no folder for the socket"))?;
    let dir = path.parent().unwrap();
    storage::private(dir)?;
    let meta = std::fs::symlink_metadata(dir)?;
    if !meta.is_dir() || meta.uid() != nix::unistd::getuid().as_raw() {
        return Err(io::Error::other("the folder of the socket is not ours"));
    }
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let listener = UnixListener::bind(&path)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}
pub enum Call {
    Joined(u64),
    Said(V),
    Left(u64),
}
pub fn accept(listener: UnixListener, tell: impl Fn(Call) -> bool + Clone + Send + 'static) {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let hub = Hub::start();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            if !same_user(&stream) || hub.windows() >= WINDOWS {
                continue;
            }
            let Ok(mut out) = stream.try_clone() else {
                continue;
            };
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let events = hub.join(id);
            std::thread::spawn(move || {
                for line in events {
                    if out.write_all(line.as_bytes()).is_err() {
                        break;
                    }
                }
                let _ = out.shutdown(std::net::Shutdown::Both);
            });
            let tell = tell.clone();
            std::thread::spawn(move || {
                if tell(Call::Joined(id)) {
                    protocol::lines(BufReader::new(stream), |mut c| {
                        // Only the agent says who is speaking.
                        c["_window"] = json!(id);
                        tell(Call::Said(c))
                    })
                }
                hub.leave(id);
                tell(Call::Left(id));
            });
        }
    });
}
/// Stand between a window that knows only standard input and the detached agent.
/// None: there is no agent to talk to.
pub fn bridge() -> Option<io::Result<()>> {
    let stream = UnixStream::connect(socket()?).ok()?;
    if !same_user(&stream) {
        return Some(Err(io::Error::other("the agent belongs to someone else")));
    }
    let mut to = stream.try_clone().ok()?;
    std::thread::spawn(move || {
        let _ = io::copy(&mut io::stdin().lock(), &mut to);
        // The window has gone. The agent goes on.
        let _ = to.shutdown(std::net::Shutdown::Both);
    });
    let mut from = BufReader::new(stream);
    let mut out = io::stdout().lock();
    let mut line = vec![];
    loop {
        line.clear();
        match io::BufRead::read_until(&mut from, b'\n', &mut line) {
            Ok(0) | Err(_) => return Some(Ok(())),
            Ok(_) => {}
        }
        if out.write_all(&line).and_then(|_| out.flush()).is_err() {
            return Some(Ok(()));
        }
    }
}

//! What differs between the systems Argonaut runs on. Everything above asks here and
//! has no `cfg(target_os)` of its own.
pub mod about;
pub mod anywhere;
pub mod dirs;
pub mod fence;
pub mod health;
pub mod limit;
pub mod notice;
pub mod service;
pub mod tools;
pub mod user;

use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
};

/// Where a program is, if it is there and can be started.
pub fn which(name: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join(name))
        .find(|p| {
            p.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}
/// What was written before this comes to the disk before anything written after it, so a file that takes the
/// place of another one is never half of it, even when the power goes.
pub fn settle(file: &File) -> io::Result<()> {
    // `sync_all` of a Mac empties the whole cache of the disk, and takes eight times as long.
    #[cfg(target_os = "macos")]
    {
        use nix::libc;
        use std::os::fd::AsRawFd;
        // SAFETY: the file is open, and this call takes nothing but its number.
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_BARRIERFSYNC) } == 0 {
            return Ok(());
        }
    }
    file.sync_all()
}
/// How many bytes can still be written at a place.
#[allow(clippy::useless_conversion, clippy::unnecessary_cast)] // the numbers differ in size
pub fn room(at: &Path) -> io::Result<u64> {
    let disk = nix::sys::statvfs::statvfs(at)?;
    Ok(u64::from(disk.blocks_available()).saturating_mul(disk.fragment_size() as u64))
}

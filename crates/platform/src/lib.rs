//! What differs between the systems Argonaut runs on. Everything above asks here and
//! has no `cfg(target_os)` of its own.
pub mod about;
pub mod dirs;
pub mod fence;
pub mod limit;
pub mod notice;
pub mod service;
pub mod tools;
pub mod user;

use std::{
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
/// How many bytes can still be written at a place.
#[allow(clippy::useless_conversion, clippy::unnecessary_cast)] // the numbers differ in size
pub fn room(at: &Path) -> io::Result<u64> {
    let disk = nix::sys::statvfs::statvfs(at)?;
    Ok(u64::from(disk.blocks_available()).saturating_mul(disk.fragment_size() as u64))
}

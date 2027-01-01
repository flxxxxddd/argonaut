//! How this computer is doing, as far as it costs nothing to know.
use std::{path::Path, process::Command};

/// Each of them prints services that have failed, one in a line with its name first.
pub fn failed() -> Vec<Command> {
    if cfg!(target_os = "macos") {
        return vec![];
    }
    [None, Some("--user")]
        .map(|whose| {
            let mut cmd = Command::new("systemctl");
            cmd.args(whose)
                .args(["--failed", "--plain", "--no-legend", "--no-pager"]);
            cmd
        })
        .into()
}
/// How much of a disk is taken, of a hundred, and how many bytes are left.
#[allow(clippy::useless_conversion, clippy::unnecessary_cast)] // the numbers differ in size
pub fn disk(at: &Path) -> Option<(u64, u64)> {
    let d = nix::sys::statvfs::statvfs(at).ok()?;
    let [all, free, left] = [d.blocks(), d.blocks_free(), d.blocks_available()].map(u64::from);
    let taken = all.saturating_sub(free);
    let share = (taken * 100).checked_div(taken + left)?;
    Some((share, left.saturating_mul(d.fragment_size() as u64)))
}
/// How much of the memory is taken, of a hundred. A Mac fills all of it on purpose, so there it says nothing.
pub fn memory() -> Option<u64> {
    let all = std::fs::read_to_string("/proc/meminfo").ok()?;
    let of = |name: &str| {
        let line = all.lines().find(|l| l.starts_with(name))?;
        line.split_whitespace().nth(1)?.parse::<u64>().ok()
    };
    let (total, left) = (of("MemTotal:")?, of("MemAvailable:")?);
    (100 * total.saturating_sub(left)).checked_div(total)
}
/// How much there is to do for each core, over five minutes, of a hundred.
pub fn load() -> Option<u64> {
    let mut all = [0f64; 3];
    // SAFETY: it writes at most as many numbers as there is room for.
    let n = unsafe { nix::libc::getloadavg(all.as_mut_ptr(), 3) };
    let cores = std::thread::available_parallelism().ok()?.get() as f64;
    (n >= 2).then(|| (all[1] * 100. / cores) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disk_is_never_more_than_full() {
        let (share, _) = disk(Path::new("/")).unwrap();
        assert!(share <= 100);
        assert!(memory().is_none_or(|m| m <= 100));
        assert!(load().is_some());
        assert!(disk(Path::new("/no/such/place")).is_none())
    }
}

//! What to tell a model about this computer. Nothing that names the user or the machine.
use std::sync::OnceLock;

/// For example `Arch Linux, sway` or `macOS 26.1`. The same words until the program ends.
pub fn system() -> &'static str {
    static WORDS: OnceLock<String> = OnceLock::new();
    WORDS.get_or_init(|| {
        if cfg!(target_os = "macos") {
            let mut cmd = std::process::Command::new("/usr/bin/sw_vers");
            let out = crate::limit::output(
                cmd.arg("-productVersion"),
                None,
                std::time::Duration::from_secs(5),
            );
            let version = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
            return format!("macOS {}", version.unwrap_or_default())
                .trim()
                .into();
        }
        let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        linux(&release, &desktop)
    })
}
fn linux(release: &str, desktop: &str) -> String {
    let name = release
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .map(|n| n.trim_matches('"'))
        .filter(|n| !n.is_empty())
        .unwrap_or("Linux");
    match desktop.split(':').next().unwrap_or_default() {
        "" => name.into(),
        desktop => format!("{name}, {desktop}"),
    }
}
/// How a program with a window is started so that it outlives the command.
pub const START: &str = if cfg!(target_os = "macos") {
    "open"
} else {
    "setsid -f"
};

#[cfg(test)]
mod tests {
    #[test]
    fn words_of_a_linux() {
        let release = "NAME=\"Arch\"\nPRETTY_NAME=\"Arch Linux\"\n";
        assert_eq!(super::linux(release, "sway:wlroots"), "Arch Linux, sway");
        assert_eq!(super::linux("", ""), "Linux");
    }
}

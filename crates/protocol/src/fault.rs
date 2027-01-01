//! Whether a command that the user has run went wrong.

/// It did, and was not stopped by hand. For some a one is an answer and no error.
pub fn failed(command: &str, code: i64) -> bool {
    let first = command.split_whitespace().find(|w| !w.contains('='));
    let name = first.unwrap_or_default().rsplit('/').next();
    let asks = [
        "grep", "rg", "egrep", "fgrep", "diff", "cmp", "test", "[", "[[", "pgrep", "false",
        "which", "command", "type", "exit",
    ];
    match code {
        0 | 130 | 131 | 137 | 141 | 143 | 146..=148 => false,
        1 => !asks.contains(&name.unwrap_or_default()),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn not_every_code_is_a_failure() {
        assert!(failed("cargo build", 101));
        assert!(failed("", 1));
        assert!(!failed("cargo run", 130));
        assert!(!failed("LC_ALL=C /usr/bin/grep x y", 1));
        assert!(failed("grep x y", 2));
    }
}

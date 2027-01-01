//! What a shell says of the commands in it, so that one that has failed can be given to the agent. The marks are those of
//! `OSC 133`. fish writes them by itself, zsh and bash are asked to. Nothing of the user is changed for that.
use crate::storage;
use std::{ffi::OsString, path::Path};

/// A command that is over.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Over {
    /// the how manieth it was
    pub n: u64,
    pub command: String,
    pub code: i32,
    /// the rows it has written, and the one it was typed in
    pub rows: (u64, u64),
}
#[derive(Default)]
pub struct Marks {
    n: u64,
    runs: Option<(String, u64)>,
    pub over: Option<Over>,
}
fn plain(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let text = text.chars().map(|c| if c.is_control() { ' ' } else { c });
    text.take(600).collect::<String>().trim().into()
}
fn decoded(text: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    let mut at = 0;
    while let Some(b) = text.get(at) {
        let hex = || std::str::from_utf8(text.get(at + 1..at + 3)?).ok();
        match hex()
            .filter(|_| *b == b'%')
            .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            Some(b) => {
                out.push(b);
                at += 3
            }
            None => {
                out.push(*b);
                at += 1
            }
        }
    }
    out
}
impl Marks {
    /// `row` is where the cursor stands, in rows of all that was printed.
    pub fn read(&mut self, params: &[&[u8]], row: u64) {
        match params {
            [b"133", b"C", more @ ..] => {
                // a `;` in the command has cut it
                let all = more.join(&b';');
                let command = match all.strip_prefix(b"cmdline_url=") {
                    Some(t) => plain(&decoded(t)),
                    None => plain(all.strip_prefix(b"cmdline=").unwrap_or_default()),
                };
                self.runs = Some((command, row));
                self.over = None
            }
            [b"133", b"D", more @ ..] => {
                let code = more
                    .first()
                    .and_then(|c| std::str::from_utf8(c).ok()?.parse().ok());
                if let Some((command, from)) = self.runs.take() {
                    self.n += 1;
                    self.over = Some(Over {
                        n: self.n,
                        command,
                        code: code.unwrap_or(0),
                        rows: (from.saturating_sub(1), row),
                    })
                }
            }
            _ => {}
        }
    }
}
impl Over {
    pub fn bad(&self) -> bool {
        argonaut_protocol::fault::failed(&self.command, self.code.into())
    }
}

const ZSH: &str = r#"# Argonaut: a shell in its window says when a command is over, and how. Your own files are read as always.
if [[ -n "${ARGONAUT_ZDOTDIR+x}" ]]; then
  export ZDOTDIR="$ARGONAUT_ZDOTDIR"
  unset ARGONAUT_ZDOTDIR
else
  unset ZDOTDIR
fi
[[ -r "${ZDOTDIR:-$HOME}/.zshenv" ]] && source "${ZDOTDIR:-$HOME}/.zshenv"
if [[ -o interactive ]]; then
  _argonaut_begins() { print -rn -- $'\e]133;C;cmdline='"${1//[[:cntrl:]]/ }"$'\a' }
  _argonaut_over() { print -rn -- $'\e]133;D;'"$?"$'\a' }
  autoload -Uz add-zsh-hook
  add-zsh-hook preexec _argonaut_begins
  add-zsh-hook precmd _argonaut_over
fi
"#;
/// What a shell of the user is started with, so that it tells. `state` is a folder of ours.
pub fn asks(shell: &str, state: &Path) -> Vec<(OsString, OsString)> {
    match shell.rsplit('/').next().unwrap_or_default() {
        "zsh" => {
            let dir = state.join("shell");
            let file = dir.join(".zshenv");
            let there = std::fs::read(&file).is_ok_and(|t| t == ZSH.as_bytes());
            if !there && (storage::private(&dir).is_err() || std::fs::write(&file, ZSH).is_err()) {
                return vec![];
            }
            let mut out = vec![("ZDOTDIR".into(), dir.into())];
            if let Some(own) = std::env::var_os("ZDOTDIR") {
                out.push(("ARGONAUT_ZDOTDIR".into(), own))
            }
            out
        }
        // what stands in the files of the user comes after this, and wins. One before 4.4 knows no `PS0`, and says nothing.
        "bash" => vec![
            (
                "PS0".into(),
                r#"\e]133;C;cmdline=$(HISTTIMEFORMAT= history 1 | { read -r _ c; printf %s "$c"; })\a"#.into(),
            ),
            (
                "PROMPT_COMMAND".into(),
                r#"printf '\033]133;D;%s\007' "$?""#.into(),
            ),
        ],
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(lines: &[&str]) -> Marks {
        let mut m = Marks::default();
        for (row, l) in lines.iter().enumerate() {
            let parts: Vec<_> = l.split(';').map(str::as_bytes).collect();
            m.read(&parts, 10 * row as u64)
        }
        m
    }
    #[test]
    fn a_command_has_an_end_and_a_code() {
        let m = all(&[
            "133;D;0",
            "133;A",
            "133;C;cmdline_url=echo%20a%3B%20false",
            "133;D;2",
        ]);
        let o = m.over.unwrap();
        assert_eq!(
            (&*o.command, o.code, o.n, o.rows),
            ("echo a; false", 2, 1, (19, 30))
        );
        let m = all(&["133;C;cmdline=a;b", "133;D;1", "133;C;cmdline=c"]);
        assert_eq!(
            (m.over, m.runs.unwrap().0),
            (None, "c".into()),
            "another one runs"
        );
        assert_eq!(all(&["133;D;1"]).over, None, "only an empty line");
    }
}

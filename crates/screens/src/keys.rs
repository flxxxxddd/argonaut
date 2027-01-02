//! Keys by their names: `enter`, `ctrl+a`, `shift+tab`, `cmd+shift+k`.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Key {
    /// `a`, `enter`, `left`
    pub name: String,
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    /// cmd, or the key with the logo
    pub logo: bool,
}
const NAMES: [(&str, &str); 24] = [
    ("return", "enter"),
    ("enter", "enter"),
    ("esc", "escape"),
    ("escape", "escape"),
    ("tab", "tab"),
    ("space", "space"),
    ("backspace", "backspace"),
    ("del", "delete"),
    ("delete", "delete"),
    ("left", "left"),
    ("arrowleft", "left"),
    ("right", "right"),
    ("arrowright", "right"),
    ("up", "up"),
    ("arrowup", "up"),
    ("down", "down"),
    ("arrowdown", "down"),
    ("home", "home"),
    ("end", "end"),
    ("pageup", "pageup"),
    ("pagedown", "pagedown"),
    ("insert", "insert"),
    ("plus", "+"),
    ("minus", "-"),
];
impl Key {
    pub fn read(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let wrong = || {
            format!(
                "there is no key {text:?}. Write enter, escape, tab, ctrl+a, shift+tab or one letter"
            )
        };
        let mut key = Self::default();
        let parts: Vec<&str> = if text.chars().count() == 1 {
            vec![text]
        } else {
            text.split(['+', '-']).map(str::trim).collect()
        };
        let Some((last, held)) = parts.split_last() else {
            return Err(wrong());
        };
        for h in held {
            match h.to_lowercase().as_str() {
                "ctrl" | "control" => key.control = true,
                "alt" | "option" => key.alt = true,
                "shift" => key.shift = true,
                "cmd" | "meta" | "super" | "command" | "logo" | "main" => key.logo = true,
                _ => return Err(wrong()),
            }
        }
        let low = last.to_lowercase();
        key.name = match NAMES.iter().find(|n| n.0 == low) {
            Some(n) => n.1.into(),
            None if last.chars().count() == 1 => {
                let c = last.chars().next().unwrap();
                key.shift |= c.is_uppercase();
                low
            }
            None if low
                .strip_prefix('f')
                .and_then(|n| n.parse::<u8>().ok())
                .is_some_and(|n| (1..=12).contains(&n)) =>
            {
                low
            }
            None => return Err(wrong()),
        };
        Ok(key)
    }
    /// What it writes, when it writes something.
    pub fn text(&self) -> Option<String> {
        if self.control || self.alt || self.logo {
            return None;
        }
        match self.name.as_str() {
            "enter" => Some("\r".into()),
            "space" => Some(" ".into()),
            n if n.chars().count() == 1 => Some(if self.shift {
                n.to_uppercase()
            } else {
                n.into()
            }),
            _ => None,
        }
    }
    /// Its number on a board with a cable.
    pub fn usb(&self) -> Option<u8> {
        Some(match self.name.as_str() {
            "enter" => 40,
            "escape" => 41,
            "backspace" => 42,
            "tab" => 43,
            "space" => 44,
            "-" => 45,
            "=" | "+" => 46,
            "[" => 47,
            "]" => 48,
            ";" => 51,
            "'" => 52,
            "`" => 53,
            "," => 54,
            "." => 55,
            "/" => 56,
            "delete" => 76,
            "home" => 74,
            "end" => 77,
            "pageup" => 75,
            "pagedown" => 78,
            "right" => 79,
            "left" => 80,
            "down" => 81,
            "up" => 82,
            "0" => 39,
            n if n.len() == 1 => match n.as_bytes()[0] {
                c @ b'a'..=b'z' => c - b'a' + 4,
                c @ b'1'..=b'9' => c - b'1' + 30,
                _ => return None,
            },
            _ => return None,
        })
    }
    /// The way a browser calls it: its name, the key on the board, and its old number.
    pub fn web(&self) -> (String, String, u32) {
        let f = |key: &str, code: &str, n| (key.to_owned(), code.to_owned(), n);
        match self.name.as_str() {
            "enter" => f("Enter", "Enter", 13),
            "escape" => f("Escape", "Escape", 27),
            "tab" => f("Tab", "Tab", 9),
            "space" => f(" ", "Space", 32),
            "backspace" => f("Backspace", "Backspace", 8),
            "delete" => f("Delete", "Delete", 46),
            "left" => f("ArrowLeft", "ArrowLeft", 37),
            "up" => f("ArrowUp", "ArrowUp", 38),
            "right" => f("ArrowRight", "ArrowRight", 39),
            "down" => f("ArrowDown", "ArrowDown", 40),
            "home" => f("Home", "Home", 36),
            "end" => f("End", "End", 35),
            "pageup" => f("PageUp", "PageUp", 33),
            "pagedown" => f("PageDown", "PageDown", 34),
            "insert" => f("Insert", "Insert", 45),
            n if n.len() > 1 && n.starts_with('f') => {
                let i: u32 = n[1..].parse().unwrap_or(1);
                (format!("F{i}"), format!("F{i}"), 111 + i)
            }
            n => {
                let c = n.chars().next().unwrap_or(' ');
                let up = c.to_ascii_uppercase();
                let key = if self.shift {
                    c.to_uppercase().to_string()
                } else {
                    n.to_owned()
                };
                match c {
                    'a'..='z' => (key, format!("Key{up}"), up as u32),
                    '0'..='9' => (key, format!("Digit{c}"), c as u32),
                    _ => (key, String::new(), 0),
                }
            }
        }
    }
    /// What is held, in the numbers of a browser.
    pub fn held(&self) -> u32 {
        self.alt as u32 + 2 * self.control as u32 + 4 * self.logo as u32 + 8 * self.shift as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        let k = |t| Key::read(t).unwrap();
        assert_eq!(k("Return").web().0, "Enter");
        assert_eq!(k("a").text().unwrap(), "a");
        assert_eq!(k("A").text().unwrap(), "A");
        assert_eq!(k("-").text().unwrap(), "-");
        assert_eq!(k("+").text().unwrap(), "+");
        assert_eq!(k("я").text().unwrap(), "я");
        let all = k("ctrl+shift+K");
        assert!(all.control && all.shift && all.text().is_none());
        assert_eq!(all.held(), 10);
        assert_eq!(k("f5").web().2, 116);
        assert_eq!(k("cmd-a").web(), ("a".into(), "KeyA".into(), 65));
        for bad in ["", "hyper+a", "f13", "enterr"] {
            assert!(Key::read(bad).is_err(), "{bad}")
        }
    }
}

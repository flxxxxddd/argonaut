//! What is said to the program that reads aloud, and what it says back: one JSON object in a line.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    /// The next text. They are read one after the other, as they come.
    Say {
        id: u64,
        text: String,
        /// how long it is quiet after it, in milliseconds
        #[serde(default)]
        rest: u32,
    },
    /// How it reads from now on. Nothing in it is needed.
    How {
        /// whose voice: `F1` to `F5`, `M1` to `M5`
        #[serde(default)]
        voice: Option<String>,
        #[serde(default)]
        speed: Option<f32>,
        /// the language of the user, for a text that could be in several
        #[serde(default)]
        lang: Option<String>,
    },
    /// On from the text with this id, back or ahead.
    From(u64),
    Pause(bool),
    /// A short sound over all the rest.
    Ring(Ring),
    /// Silence, at once, and that is the end.
    Hush,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ring {
    /// it is your turn to speak
    Listens,
    /// something waits for you on the screen
    Waits,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Told {
    /// This text is heard now, for so many milliseconds.
    Begins {
        id: u64,
        ms: u32,
    },
    /// It is over, or there was nothing in it that can be said.
    Ends(u64),
    /// How loud it is, from 0 to 1. About twenty times in a second.
    Loud(f32),
    /// Everything was read that has come so far.
    Quiet,
    Failed(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_lines_are_as_they_are_written_down() {
        let read = |s: &str| serde_json::from_str::<Order>(s).unwrap();
        let say = Order::Say {
            id: 3,
            text: "Hi.".into(),
            rest: 0,
        };
        assert_eq!(read(r#"{"say":{"id":3,"text":"Hi."}}"#), say);
        assert_eq!(read(r#""hush""#), Order::Hush);
        assert_eq!(read(r#"{"ring":"listens"}"#), Order::Ring(Ring::Listens));
        let how = Order::How {
            voice: None,
            speed: Some(1.2),
            lang: None,
        };
        assert_eq!(read(r#"{"how":{"speed":1.2}}"#), how);
        let told = serde_json::to_string(&Told::Begins { id: 1, ms: 900 }).unwrap();
        assert_eq!(told, r#"{"begins":{"id":1,"ms":900}}"#);
    }
}

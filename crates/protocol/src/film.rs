//! The way the files have gone in a chat, step by step.
use crate::Text;

wire! {
    pub struct Film {
        pub chat: Text,
        /// all of it, the oldest first; nothing when only some frames were asked for
        pub shots: Option<Vec<Shot>>,
        /// the questions between them
        pub asks: Vec<Asked>,
        pub frames: Vec<Frame>,
        pub back: Option<WentBack>,
    }
    pub struct Asked {
        pub message: Text,
        pub text: Text,
        pub at: u64,
    }
    /// A step that has changed something, or a command.
    pub struct Shot {
        pub id: Text,
        /// `edit`, `command`, `back` when the project was put back to `to`, `undo` when it was only some of it, `race`
        /// and `helper` for what was taken from others, and `other`
        pub kind: Text,
        pub to: Text,
        pub message: Text,
        pub at: u64,
        /// the words of the agent before it
        pub say: Text,
        pub why: Text,
        pub command: Text,
        pub code: Option<i64>,
        pub output: Text,
        pub took: Option<f64>,
        pub files: Vec<Turn>,
        /// so many more files have changed, and there is no copy of them
        pub more: Option<u64>,
    }
    /// A file that is another one after a step.
    pub struct Turn {
        /// its frame is asked for with that
        pub id: Text,
        pub path: Text,
        /// `new`, `changed` or `gone`
        pub state: Text,
        pub added: u64,
        pub removed: u64,
    }
    /// All lines of a file around a step, as a diff.
    pub struct Frame {
        pub id: Text,
        pub diff: Text,
        pub binary: bool,
        pub problem: Text,
    }
    pub struct WentBack {
        /// after this shot, or before all of them when it is empty
        pub to: Text,
        pub preview: bool,
        pub files: Vec<Returns>,
        /// so many can not
        pub stay: u64,
        pub done: bool,
        pub problem: Text,
    }
    /// What becomes of a file that goes back.
    pub struct Returns {
        pub path: Text,
        /// `back`, `goes`, `joined` with what somebody else has written there, or `over` when that goes too. With
        /// `conflict`, `outside` and `lost` it stays as it is.
        pub how: Text,
        pub added: u64,
        pub removed: u64,
    }
}

//! What a chat looks at: a page, a phone, or a program of the desktop.
use serde::Serialize;

use crate::Text;

wire! {
    /// One that is open, and the state it is in.
    pub struct Scene {
        pub id: Text,
        pub chat: Text,
        /// `page`, `phone` or `app`
        pub kind: Text,
        /// what runs the phone: `xcode`, `x86sim` or `android`
        pub phone: Text,
        /// what was asked for
        pub what: Text,
        pub title: Text,
        /// the address of a page, the program in front of a phone
        pub place: Text,
        pub size: SceneSize,
        pub dark: bool,
        pub loading: bool,
        /// what it waits for
        pub wait: Text,
        pub error: Text,
        pub back: bool,
        pub forward: bool,
        /// what the agent does on it right now
        pub does: Text,
        pub server: Option<SceneServer>,
        /// what is done is recorded
        pub film: bool,
        pub gone: bool,
    }
    /// In points, with so many dots for each.
    pub struct SceneSize {
        pub w: f64,
        pub h: f64,
        pub dots: f64,
        /// it is held in a hand
        pub hand: bool,
    }
    pub struct SceneServer {
        pub name: Text,
        pub runs: bool,
    }
    pub struct Scenes {
        pub chat: Text,
        pub open: Vec<Scene>,
        pub can: Box<Can>,
    }
    /// What can be opened on this computer.
    pub struct Can {
        pub browsers: Vec<Called>,
        /// how large Obscura is, when there is one for this computer
        pub obscura: Option<Load>,
        /// why there is no hidden screen for programs of the desktop
        pub desktop: Option<Text>,
        pub x86sim: bool,
        pub xcode: bool,
        pub axe: bool,
        pub adb: bool,
        pub mac: bool,
        pub ffmpeg: bool,
        /// how the project can be shown, the best guess first
        pub ways: Vec<SceneWay>,
        /// so many steps were recorded last
        pub film: Option<u64>,
    }
    pub struct Called {
        pub id: Text,
        pub name: Text,
    }
    pub struct Load {
        pub bytes: u64,
        pub version: Text,
    }
    pub struct SceneWay {
        /// nothing when it is only files
        pub command: Text,
        pub name: Text,
        pub at: Text,
    }
    /// A picture of it. The next one comes when this one was `seen`.
    pub struct SceneFrame {
        pub id: Text,
        pub n: u64,
        /// `image/jpeg` or `image/png`
        pub kind: Text,
        /// in base64
        pub data: Text,
        /// every dot of it
        pub sharp: bool,
    }
    pub struct SceneLog {
        pub id: Text,
        pub rows: Vec<SceneRow>,
        /// those before it have gone
        pub clear: bool,
    }
    pub struct SceneRow {
        pub n: u64,
        pub at: u64,
        /// `log`, `warn`, `error`, `net` or `server`
        pub kind: Text,
        pub text: Text,
        pub from: Text,
        pub status: Option<u64>,
        pub ms: Option<u64>,
        pub bytes: Option<u64>,
        pub times: Option<u64>,
    }
    #[derive(Copy)]
    pub struct SceneArea {
        pub x: f64,
        pub y: f64,
        pub w: f64,
        pub h: f64,
    }
    pub struct SceneUnder {
        pub id: Text,
        pub area: SceneArea,
        pub name: Text,
        pub n: u64,
    }
    /// What was pointed at, ready to go along with a question.
    pub struct ScenePicked {
        pub id: Text,
        pub chat: Text,
        pub name: Text,
        pub text: Text,
        pub path: Text,
        pub area: SceneArea,
    }
    /// Something did not work, or has come to its end.
    pub struct SceneNote {
        pub id: Text,
        pub chat: Text,
        pub act: Text,
        pub text: Text,
        pub good: bool,
    }
    pub struct SceneCells {
        pub id: Text,
        pub cells: Vec<SceneShot>,
    }
    pub struct SceneShot {
        pub id: Text,
        pub name: Text,
        pub path: Text,
        pub w: f64,
        pub h: f64,
    }
    pub struct SceneFilm {
        pub id: Text,
        pub steps: u64,
        pub words: Text,
        pub seconds: f64,
        pub video: Option<Text>,
    }
    pub struct Phones {
        pub rows: Vec<Phone>,
    }
    pub struct Phone {
        /// `xcode`, `x86sim` or `android`
        pub kind: Text,
        pub id: Text,
        pub name: Text,
        pub os: Text,
        pub on: bool,
        pub real: bool,
        /// `phone`, `tablet`, `watch` or `tv`
        pub shape: Text,
    }
    pub struct SceneApps {
        pub id: Text,
        pub rows: Vec<Called>,
    }
    /// How far a program of others is that is being loaded.
    pub struct SceneGet {
        /// `obscura`, `axe` or `x86sim`
        pub part: Text,
        /// from 0 to 1
        pub done: Option<f64>,
        pub said: Text,
        pub ok: bool,
        pub error: Text,
        pub can: Option<Box<Can>>,
    }
    pub struct SceneGone {
        pub id: Text,
    }
    /// What was marked there, for the clipboard.
    pub struct SceneWords {
        pub id: Text,
        pub text: Text,
    }
    /// How a screen was before the first edit of an answer, and at its end.
    pub struct Seen {
        pub before: Text,
        pub after: Text,
        pub w: f64,
        pub h: f64,
        /// so much of it is not the same, from 0 to 1
        pub part: f64,
        pub screen: Text,
        pub place: Text,
    }
    /// The settings.
    pub struct Screens {
        pub on: Option<bool>,
        /// the agent looks at its work before it says that it is done
        pub look: Option<bool>,
        /// `auto`, the name of one that is here, `obscura` or `address`
        pub browser: Text,
        pub address: Text,
    }
}

fn no(b: &bool) -> bool {
    !b
}
fn none<T>(o: &Option<T>) -> bool {
    o.is_none()
}
/// What changes in the settings.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ScreensSet {
    #[serde(skip_serializing_if = "none")]
    pub on: Option<bool>,
    #[serde(skip_serializing_if = "none")]
    pub look: Option<bool>,
    #[serde(skip_serializing_if = "none")]
    pub browser: Option<Text>,
    #[serde(skip_serializing_if = "none")]
    pub address: Option<Text>,
}
/// Which one to open. One of its fields says what it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SceneOpen {
    pub chat: Text,
    /// a name for the chat as long as it has none, see `Send::draft`
    pub draft: Text,
    #[serde(skip_serializing_if = "none")]
    pub project: Option<Text>,
    #[serde(skip_serializing_if = "none")]
    pub address: Option<Text>,
    #[serde(skip_serializing_if = "no")]
    pub serve: bool,
    #[serde(skip_serializing_if = "none")]
    pub command: Option<Text>,
    #[serde(skip_serializing_if = "none")]
    pub device: Option<Text>,
    #[serde(skip_serializing_if = "none")]
    pub app: Option<Text>,
    #[serde(skip_serializing_if = "none")]
    pub program: Option<Text>,
    /// `phone`, `tablet`, `computer` or `1024x768`
    #[serde(skip_serializing_if = "none")]
    pub size: Option<Text>,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(tag = "touch", rename_all = "kebab-case")]
pub enum SceneTouch {
    Down {
        x: f64,
        y: f64,
        count: u32,
        right: bool,
    },
    Move {
        x: f64,
        y: f64,
    },
    Up {
        x: f64,
        y: f64,
        count: u32,
        right: bool,
    },
    Wheel {
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
    },
}
/// What is done to one of them. All places are in its points.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "act", rename_all = "kebab-case")]
#[rustfmt::skip]
pub enum SceneAct {
    Open(Box<SceneOpen>),
    Devices,
    /// its pictures come from now on, at most so large
    Watch { id: Text, wide: u32, high: u32 },
    Unwatch { id: Text },
    /// the last picture was drawn
    Seen { id: Text },
    Touch { id: Text, #[serde(flatten)] touch: SceneTouch },
    Key { id: Text, key: Text },
    /// what is marked there
    Copy { id: Text },
    Text { id: Text, text: String },
    Go { id: Text, address: String },
    Back { id: Text },
    Forward { id: Text },
    Reload { id: Text },
    Size { id: Text, size: Text },
    Dark { id: Text, on: bool },
    /// of a phone: `home`, `back`, `lock`, `left`, `right`…
    Button { id: Text, button: Text },
    /// of a phone: `small`, `normal`, `large`, `huge`
    Letters { id: Text, letters: Text },
    Install { id: Text, path: Text },
    Apps { id: Text },
    /// what a page has stored
    Forget { id: Text },
    Under { id: Text, x: f64, y: f64, n: u64 },
    Pick { id: Text, x: f64, y: f64 },
    Shot { id: Text, whole: bool },
    Matrix { id: Text },
    Record { id: Text },
    Stop { id: Text },
    Replay { id: Text },
    /// what it has said goes
    Clear { id: Text },
    Close { id: Text },
}

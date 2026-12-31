//! What the window of Argonaut is drawn with. It knows nothing about chats
pub mod area;
pub mod assets;
pub mod code;
pub mod kit;
pub mod look;
pub mod marks;
pub mod motion;
pub mod prose;
pub mod scaled;
#[cfg(all(feature = "shots", target_os = "linux"))]
pub mod shots;
pub mod words;

pub use kit::*;
pub use look::Look;
pub use marks::*;
pub use scaled::{arrive, scaled};

/// fonts, icons and colours; the look follows the desktop and the files of the user from now on
pub fn begin(files: look::Files, cx: &mut gpui::App) {
    assets::fonts(cx);
    look::begin(files, cx);
}

//! What the window of Argonaut is drawn with. It knows nothing about chats
pub mod area;
pub mod assets;
pub mod code;
pub mod diagram;
pub mod flow;
pub mod folds;
pub mod formula;
pub mod kit;
pub mod light;
pub mod look;
pub mod marks;
pub mod motion;
pub mod prose;
pub mod pulse;
pub mod scaled;
pub mod scroll;
pub mod sets;
#[cfg(all(feature = "shots", unix))]
pub mod shots;
pub mod waves;
pub mod words;

pub use folds::{Fold, Unfold, Work, fold, todo, unfold, work};
pub use kit::*;
pub use light::{aurora, edge};
pub use look::Look;
pub use marks::*;
pub use pulse::Pulse;
pub use scaled::{arrive, scaled};
pub use scroll::{Roll, scroller};

/// fonts, icons and colours; the look follows the desktop and the files of the user from now on
pub fn begin(files: look::Files, cx: &mut gpui::App) {
    assets::fonts(cx);
    look::begin(files, cx);
}

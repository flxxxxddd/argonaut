//! The window of Argonaut.
//!
//! [`host::Host`] has everything there is to know, [`page::Page`] puts the parts on the screen. A part reads from the
//! host and changes things only through it; what it draws is made anew for every frame.
#[cfg(target_os = "macos")]
mod bare;
pub mod bring;
pub mod chats;
mod clip;
pub mod column;
pub mod composer;
pub mod dock;
pub mod film;
mod floor;
mod frame;
mod glass;
pub mod hands;
mod head;
pub mod host;
mod large;
mod menus;
pub mod models;
mod more;
pub mod page;
pub mod palette;
pub mod pane;
mod parts;
pub mod prefs;
pub mod renew;
pub mod repo;
pub mod run;
pub mod settings;
pub mod side;
mod single;
pub mod small;
pub mod spots;
pub mod stage;
mod start;
pub mod talk;
pub mod terminal;
pub mod tiles;
pub mod time;
pub mod usage;
pub mod voice;

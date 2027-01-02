//! A window without the window.
//!
//! [`Desk`] has everything the chats show and knows what to ask the engine for. It draws nothing, waits for nothing and
//! starts nothing: events go in, commands come out of [`Desk::out`], and what only a window can do comes out of
//! [`Desk::said`]. [`Wire`] is the process on the other side.
pub mod bring;
mod desk;
pub mod diff;
pub mod film;
pub mod grid;
pub mod keys;
pub mod names;
pub mod palette;
pub mod race;
pub mod recipe;
pub mod review;
pub mod slash;
pub mod spent;
pub mod stage;
mod talk;
mod wire;
pub mod words;

pub use argonaut_protocol as protocol;
pub use desk::{Desk, Health, MOST, Said, Shared, Shell, failed, given};
pub use talk::{Block, Compacting, Known, Scope, Screens, Talk, TalkId, plain, told};
pub use wire::{News, Wire, engine};

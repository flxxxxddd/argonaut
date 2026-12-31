//! Speech to text. All of it happens on this computer: the sound goes from the microphone into a file that only the
//! user can read, whisper writes down what is said in it, and the file is gone.
mod hear;
mod mic;
pub mod model;
mod sound;

pub use {
    hear::{Stop, hear},
    mic::Mic,
    sound::Sound,
};

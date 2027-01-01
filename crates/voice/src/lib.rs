//! Speech, both ways. All of it happens on this computer: the sound goes from the microphone into a file that only the
//! user can read, whisper writes down what is said in it, and the file is gone. And what is written is read aloud by a
//! program beside this one, with a voice that is made there.
mod hear;
mod mic;
pub mod model;
mod say;
mod sound;
pub mod voices;
pub mod wire;

pub use {
    hear::{Stop, hear},
    mic::Mic,
    say::Speaker,
    sound::{Sound, resampled},
};

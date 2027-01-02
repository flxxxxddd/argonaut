//! The lines between the engine and its windows, as types.
//!
//! A window writes [`Command`]s and reads [`Event`]s, one JSON object in a line. What a window does not know it leaves
//! out; what it knows but cannot read becomes empty and is told in [`Line::faults`], so an older window still shows a chat
//! that a newer engine has written.
//!
//! `docs/protocol.md` says what the lines mean.
use std::{cell::RefCell, sync::Arc};

use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::Value;

/// A struct whose fields may all be missing, `null` or of a kind nobody has thought of.
macro_rules! wire {
    ($($(#[$m:meta])* $v:vis struct $name:ident { $($(#[$f:meta])* $fv:vis $field:ident: $t:ty),* $(,)? })*) => {$(
        $(#[$m])*
        #[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
        #[serde(default)]
        $v struct $name { $($(#[$f])* #[serde(deserialize_with = "crate::lax")] $fv $field: $t),* }
    )*};
}
/// A word of a fixed set. One that is not known is the first of them.
macro_rules! word {
    ($($(#[$m:meta])* $v:vis enum $name:ident { $($(#[$f:meta])* $one:ident = $said:literal),* $(,)? })*) => {$(
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
        $v enum $name { $($(#[$f])* $one),* }
        impl $name {
            pub const ALL: &[$name] = &[$($name::$one),*];
            pub fn word(self) -> &'static str {
                match self { $($name::$one => $said),* }
            }
            pub fn read(word: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|w| w.word() == word)
            }
        }
        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let word = String::deserialize(d)?;
                Self::read(&word).ok_or_else(|| serde::de::Error::custom(format!("{} {word}", stringify!($name))))
            }
        }
        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(self.word())
            }
        }
    )*};
}

pub mod blank;
mod chat;
mod command;
mod config;
mod event;
pub mod fault;
mod film;
mod git;
pub mod mention;
mod panel;
mod scene;
pub mod seek;

pub use chat::*;
pub use command::*;
pub use config::*;
pub use event::*;
pub use film::*;
pub use git::*;
pub use panel::*;
pub use scene::*;

/// Words that many places of a window hold at once.
pub type Text = Arc<str>;

thread_local! {
    static FAULTS: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
}
pub(crate) fn faults() -> Vec<String> {
    FAULTS.with(|f| std::mem::take(&mut *f.borrow_mut()))
}
pub(crate) fn fault(text: String) {
    FAULTS.with(|f| f.borrow_mut().push(text))
}
pub(crate) fn lax<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(
    d: D,
) -> Result<T, D::Error> {
    Ok(read(Value::deserialize(d)?))
}
/// A value as what it should be, or nothing.
pub(crate) fn read<T: DeserializeOwned + Default>(v: Value) -> T {
    if v.is_null() {
        return T::default();
    }
    T::deserialize(v).unwrap_or_else(|e| {
        fault(e.to_string());
        T::default()
    })
}

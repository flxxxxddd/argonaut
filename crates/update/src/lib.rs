//! New versions: what there is, whether it is ours, and putting it in the place of this one.
//!
//! A release has a small file, the feed, that names the newest version and the sum of each archive. The feed is signed
//! with a key that is not on any server, and this program knows the other half of it. So it does not matter who hands
//! out the files. All of it waits for the net and the disk, so it is for a thread of its own.
mod feed;
mod place;

pub use feed::{FEED, KEY, New, look, newer};
pub use place::{Place, Ready, Why};

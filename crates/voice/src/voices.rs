//! The voice that reads aloud: Supertonic 3, by Supertone. One model speaks 31 languages, and ten small files make ten
//! people of it.
use std::{
    fs,
    path::{Path, PathBuf},
};

use argonaut_fetch::{Item, load};

/// What the model is used under. It is theirs, and comes from them.
pub const LICENSE: &str = "https://huggingface.co/Supertone/supertonic-3/blob/main/LICENSE";
/// Always the same version of it, the sums are of that one.
const FROM: &str = "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323";

struct File {
    /// where it is there, its name here is the end of it
    at: &'static str,
    bytes: u64,
    hash: &'static str,
}
const fn file(at: &'static str, bytes: u64, hash: &'static str) -> File {
    File { at, bytes, hash }
}
impl File {
    fn name(&self) -> &str {
        self.at.rsplit('/').next().unwrap_or(self.at)
    }
}
// the smallest first: they are of no use without the large one, and then a break costs least
#[rustfmt::skip]
const ALL: [File; 15] = [
    file("voice_styles/F1.json", 292_046, "bbdec6ee00231c2c742ad05483df5334cab3b52fda3ba38e6a07059c4563dbc2"),
    file("voice_styles/F2.json", 292_423, "7c722c6a72707b1a77f035d67f0d1351ba187738e06f7683e8c72b1df3477fc6"),
    file("voice_styles/F3.json", 290_794, "12f6ef2573baa2defa1128069cb59f203e3ab67c92af77b42df8a0e3a2f7c6ab"),
    file("voice_styles/F4.json", 291_808, "c2fa764c1225a76dfc3e2c73e8aa4f70d9ee48793860eb34c295fff01c2e032b"),
    file("voice_styles/F5.json", 291_479, "45966e73316415626cf41a7d1c6f3b4c70dbc1ba2bee5c1978ef0ce33244fc8d"),
    file("voice_styles/M1.json", 291_748, "e35604687f5d23694b8e91593a93eec0e4eca6c0b02bb8ed69139ab2ea6b0a5b"),
    file("voice_styles/M2.json", 292_055, "b76cbf62bac707c710cf0ae5aba5e31eea1a6339a9734bfae33ab98499534a50"),
    file("voice_styles/M3.json", 290_198, "ea1ac35ccb91b0d7ecad533a2fbd0eec10c91513d8951e3b25fbba99954e159b"),
    file("voice_styles/M4.json", 291_522, "ca8eefad4fcd989c9379032ff3e50738adc547eeb5e221b82593a6d7b3bac303"),
    file("voice_styles/M5.json", 291_469, "dd22b92740314321f8ae11c5e87f8dd60d060f15dd3a632b5adf77f471f77af2"),
    file("onnx/unicode_indexer.json", 277_676, "9bf7346e43883a81f8645c81224f786d43c5b57f3641f6e7671a7d6c493cb24f"),
    file("onnx/duration_predictor.onnx", 3_700_147, "c3eb91414d5ff8a7a239b7fe9e34e7e2bf8a8140d8375ffb14718b1c639325db"),
    file("onnx/text_encoder.onnx", 36_416_150, "c7befd5ea8c3119769e8a6c1486c4edc6a3bc8365c67621c881bbb774b9902ff"),
    file("onnx/vocoder.onnx", 101_424_195, "085de76dd8e8d5836d6ca66826601f615939218f90e519f70ee8a36ed2a4c4ba"),
    file("onnx/vector_estimator.onnx", 256_534_781, "883ac868ea0275ef0e991524dc64f16b3c0376efd7c320af6b53f5b780d7c61c"),
];
const fn bytes() -> u64 {
    let (mut i, mut sum) = (0, 0);
    while i < ALL.len() {
        sum += ALL[i].bytes;
        i += 1
    }
    sum
}
/// How much there is to load.
pub const MB: u64 = bytes() / 1_000_000;

/// The people of it: what their file is called, and how they are called here.
pub const WHO: [(&str, &str); 10] = [
    ("F1", "woman 1"),
    ("F2", "woman 2"),
    ("F3", "woman 3"),
    ("F4", "woman 4"),
    ("F5", "woman 5"),
    ("M1", "man 1"),
    ("M2", "man 2"),
    ("M3", "man 3"),
    ("M4", "man 4"),
    ("M5", "man 5"),
];

fn home() -> Option<PathBuf> {
    crate::model::folder("supertonic-3")
}
/// The folder of the model, when all of it is here.
pub fn find() -> Option<PathBuf> {
    home().filter(|d| whole(d))
}
fn whole(dir: &Path) -> bool {
    ALL.iter()
        .all(|f| fs::metadata(dir.join(f.name())).is_ok_and(|m| m.len() == f.bytes))
}
/// Loads what is not here yet. `on` hears how far all of it is, and can say that it is enough.
pub fn get(mut on: impl FnMut(f32) -> bool) -> Result<(), String> {
    let dir = home().ok_or("there is no home folder")?;
    let mut done = 0;
    for f in &ALL {
        let to = dir.join(f.name());
        if fs::metadata(&to).is_ok_and(|m| m.len() == f.bytes) {
            done += f.bytes;
            continue;
        }
        let url = format!("{FROM}/{}", f.at);
        let item = Item {
            url: &url,
            bytes: f.bytes,
            hash: f.hash,
        };
        load(&item, &to, |p| {
            on((done as f32 + p * f.bytes as f32) / bytes() as f32)
        })?;
        done += f.bytes
    }
    on(1.);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn it_is_here_when_all_of_it_is() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!whole(dir.path()));
        for f in &ALL {
            let it = fs::File::create(dir.path().join(f.name())).unwrap();
            // only as long, there is nothing in it
            it.set_len(f.bytes).unwrap()
        }
        assert!(whole(dir.path()));
        fs::write(dir.path().join("M3.json"), "{}").unwrap();
        assert!(!whole(dir.path()), "a part of it is not all of it");
    }
    #[test]
    fn everybody_has_a_file() {
        for (id, _) in WHO {
            assert!(ALL.iter().any(|f| f.name() == format!("{id}.json")))
        }
        assert_eq!(MB, 401)
    }
}

//! What whisper knows: one big file. A shell that has one for its own dictation shares it.
use std::{
    env, fs,
    path::{Path, PathBuf},
};

use argonaut_fetch::{Item, load};

const NAME: &str = "ggml-large-v3-turbo-q5_0.bin";
const IT: Item = Item {
    url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin",
    bytes: 574_041_195,
    hash: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
};
/// How much there is to load.
pub const MB: u64 = IT.bytes / 1_000_000;

fn home() -> Option<PathBuf> {
    folder("whisper")
}
/// Where a model lies. Large files that others can use too, so they are not in our own folder on Linux.
pub(crate) fn folder(name: &str) -> Option<PathBuf> {
    let home = PathBuf::from(env::var_os("HOME")?);
    if cfg!(target_os = "macos") {
        return Some(home.join("Library/Application Support/argonaut").join(name));
    }
    let data = env::var_os("XDG_DATA_HOME").filter(|d| !d.is_empty());
    let data = data.map_or_else(|| home.join(".local/share"), PathBuf::from);
    Some(data.join(name))
}
/// The best one that is here.
pub fn find() -> Option<PathBuf> {
    biggest(&home()?)
}
fn biggest(dir: &Path) -> Option<PathBuf> {
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|f| {
            let name = f.file_name();
            let name = name.to_string_lossy();
            name.starts_with("ggml-") && name.ends_with(".bin")
        })
        .max_by_key(|f| f.metadata().map_or(0, |m| m.len()))
        .map(|f| f.path())
}
/// Loads it. `on` hears how far it is, and can say that it is enough.
pub fn get(on: impl FnMut(f32) -> bool) -> Result<(), String> {
    let dir = home().ok_or("there is no home folder")?;
    load(&IT, &dir.join(NAME), on)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_biggest_is_the_best() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(biggest(dir.path()), None);
        for (name, size) in [
            ("ggml-tiny.bin", 3),
            ("ggml-turbo.bin", 9),
            ("ggml-turbo.part", 90),
            ("notes.txt", 50),
        ] {
            fs::write(dir.path().join(name), vec![0; size]).unwrap()
        }
        assert_eq!(biggest(dir.path()), Some(dir.path().join("ggml-turbo.bin")));
        assert_eq!(biggest(&dir.path().join("none")), None);
    }
}

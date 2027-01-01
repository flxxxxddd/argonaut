//! What this window remembers for itself. How it looks is kept by the look, all the rest by the engine.
use std::{collections::BTreeMap, fs, io, path::PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// the list of chats stands beside the talk
    pub list: bool,
    /// tab turns plan mode on and off
    pub tab_plan: bool,
    /// no notices from the desktop
    pub quiet: bool,
    /// the language that is spoken, empty to find out by itself
    pub speech: String,
    /// whose voice reads aloud, and how fast
    pub voice: String,
    pub pace: f32,
    /// every answer is read aloud as it comes
    pub aloud: bool,
    /// new versions are looked for, and come by themselves
    pub updates: bool,
    /// the version that was here the last time
    pub version: String,
    /// the size of the window when it was closed
    pub size: Option<(f32, f32)>,
    /// the chats that were open
    pub opened: Value,
    /// shortcuts that were changed, by the name of what they do
    pub keys: BTreeMap<String, String>,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            list: true,
            tab_plan: true,
            quiet: false,
            speech: String::new(),
            voice: "F1".into(),
            pace: 1.,
            aloud: false,
            updates: true,
            version: String::new(),
            size: None,
            opened: Value::Null,
            keys: BTreeMap::new(),
        }
    }
}

/// The file with them. Without a path nothing is kept, for tests.
#[derive(Default)]
pub struct Kept {
    path: Option<PathBuf>,
    pub now: Prefs,
    saved: Prefs,
}
impl Kept {
    pub fn read(path: PathBuf) -> Self {
        let now: Prefs = fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            path: Some(path),
            saved: now.clone(),
            now,
        }
    }
    pub fn save(&mut self) -> io::Result<()> {
        let Some(path) = self.path.as_ref().filter(|_| self.now != self.saved) else {
            return Ok(());
        };
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?
        }
        let new = path.with_extension("new");
        fs::write(&new, serde_json::to_vec_pretty(&self.now)?)?;
        fs::rename(&new, path)?;
        self.saved = self.now.clone();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_chosen_is_there_again() {
        let dir = std::env::temp_dir().join(format!("argonaut-prefs-{}", std::process::id()));
        let at = dir.join("window.json");
        let mut kept = Kept::read(at.clone());
        assert!(kept.now.list);
        kept.now.list = false;
        kept.save().unwrap();
        assert!(!Kept::read(at.clone()).now.list);
        // a file of a newer version, or half of one, is no reason not to start
        fs::write(&at, r#"{"list": false, "new": 1"#).unwrap();
        assert!(Kept::read(at).now.list);
        fs::remove_dir_all(dir).unwrap();
    }
}

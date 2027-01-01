use super::V;
use argonaut_platform::settle;
use std::{
    fs,
    io::{self, Write},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
};
#[derive(Clone)]
pub struct Paths {
    pub home: PathBuf,
    pub config: PathBuf,
    pub state: PathBuf,
}
impl Paths {
    pub fn discover() -> io::Result<Self> {
        let d = argonaut_platform::dirs::Dirs::discover()?;
        Ok(Self {
            config: d.config.join("config.json"),
            state: d.state,
            home: d.home,
        })
    }
}
pub fn read(p: impl AsRef<Path>) -> io::Result<V> {
    Ok(serde_json::from_slice(&fs::read(p)?)?)
}
pub fn private(p: &Path) -> io::Result<()> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(p)
}
pub fn store(p: &Path, data: &impl serde::Serialize) -> io::Result<()> {
    let dir = p.parent().ok_or(io::ErrorKind::InvalidInput)?;
    private(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    let mut buf = io::BufWriter::new(tmp.as_file_mut());
    serde_json::to_writer(&mut buf, data)?;
    buf.flush()?;
    drop(buf);
    settle(tmp.as_file())?;
    tmp.persist(p)?;
    settle(&fs::File::open(dir)?)
}

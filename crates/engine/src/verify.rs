//! Checks of a project, as the owner has written them down. Results name the state they saw.
use crate::{storage::Paths, *};
use std::path::{Path, PathBuf};

fn file(paths: &Paths, root: &str) -> PathBuf {
    paths
        .state
        .join("verify")
        .join(format!("{}.json", &compact::hex(root.as_bytes())[..24]))
}
pub fn load(paths: &Paths, root: &str) -> V {
    let v = storage::read(file(paths, root)).unwrap_or_default();
    if v["recipes"].is_array() {
        v
    } else {
        json!({"root":root,"recipes":[],"results":{}})
    }
}
pub fn save(paths: &Paths, root: &str, v: &V) -> Result<(), String> {
    storage::store(&file(paths, root), v).map_err(|_| "Could not save the checks".into())
}
pub fn checked(r: &V, root: &Path) -> Result<V, String> {
    let argv = jobs::argv(&r["argv"])?;
    let label = s(&r["label"]).trim();
    if label.is_empty() || label.chars().count() > 80 {
        return Err("A check needs a name".into());
    }
    let dir = s(&r["dir"]);
    let real = root
        .join(dir)
        .canonicalize()
        .ok()
        .filter(|p| p.starts_with(root) && p.is_dir())
        .ok_or("The folder of a check has to be inside the project")?;
    let id = s(&r["id"]);
    Ok(
        json!({"id":if id.is_empty(){token()}else{id.to_owned()},"label":label,"argv":argv,"dir":real.strip_prefix(root).unwrap(),"timeout":r["timeout"].as_u64().unwrap_or(600).clamp(1, 3600),"edits":r["edits"]==true}),
    )
}
/// Ideas from the files that are there. None of them runs before the owner saves it.
pub fn offers(root: &Path, have: &[V]) -> Vec<V> {
    let mut out = vec![];
    let mut dirs = vec![root.to_owned()];
    dirs.extend(
        std::fs::read_dir(root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.path())
            .take(60),
    );
    for d in dirs {
        let dir = d.strip_prefix(root).unwrap().display().to_string();
        let mut add = |label: &str, argv: &[&str]| {
            let label = if dir.is_empty() {
                label.to_owned()
            } else {
                format!("{label} · {dir}")
            };
            if !have
                .iter()
                .any(|h| h["argv"] == json!(argv) && h["dir"] == dir)
            {
                out.push(json!({"label":label,"argv":argv,"dir":dir,"timeout":600}))
            }
        };
        if d.join("Cargo.toml").is_file() {
            add("format", &["cargo", "fmt", "--check"]);
            add(
                "lint",
                &[
                    "cargo",
                    "clippy",
                    "--locked",
                    "--all-targets",
                    "--",
                    "-D",
                    "warnings",
                ],
            );
            add("tests", &["cargo", "test", "--locked"]);
            add("build", &["cargo", "build", "--release", "--locked"]);
        }
        if let Ok(p) = storage::read(d.join("package.json")) {
            // A script is code of the project: its name says nothing about what it does.
            for name in ["lint", "typecheck", "test", "build"] {
                if p["scripts"][name].is_string() {
                    add(name, &["npm", "run", name])
                }
            }
        }
        if d.join("go.mod").is_file() {
            add("tests", &["go", "test", "./..."])
        }
        if d.join("pyproject.toml").is_file() {
            add("tests", &["python", "-m", "pytest"])
        }
    }
    out.truncate(24);
    out
}
/// Commit, staged, unstaged and new files in one hash. None without a repository.
pub fn revision(root: &Path) -> Option<String> {
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(["-c", "core.fsmonitor=false", "-c", "core.quotepath=false"])
            .args(args)
            .current_dir(root)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| o.stdout)
    };
    let mut all = git(&["rev-parse", "HEAD"]).unwrap_or_default();
    all.extend(git(&["diff", "--no-ext-diff", "--no-textconv", "HEAD"]).unwrap_or_default());
    let new = git(&["ls-files", "--others", "--exclude-standard", "-z"])?;
    for name in new.split(|b| *b == 0).filter(|n| !n.is_empty()).take(5000) {
        use std::os::unix::ffi::OsStrExt;
        all.extend_from_slice(name);
        if let Ok(m) = std::fs::metadata(root.join(std::ffi::OsStr::from_bytes(name))) {
            all.extend(format!("{}{:?}", m.len(), m.modified().ok()).into_bytes())
        }
    }
    Some(compact::hex(&all))
}

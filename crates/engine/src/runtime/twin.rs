//! Copies of a project, one for each model that works on the same question, and the way back for the one that is taken.
//! A copy has what Git does not ignore, as it is on the disk now. Beside them lies one that nobody touches: what a model
//! has changed is what differs from it.
use super::worktree::{git, joined};
use crate::{edits::Edit, storage::Paths, *};
use std::{
    collections::BTreeMap,
    fs, io,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Component, Path, PathBuf},
};

/// A project with more than that is not copied for a question.
pub(super) const FILES: usize = 60_000;
const BYTES: u64 = 4_000_000_000;
/// This much stays free on the disk.
const SPARE: u64 = 500_000_000;
const BASE: &str = "base";

/// Where the copies of all questions are.
pub(super) fn home(paths: &Paths) -> PathBuf {
    paths.state.with_file_name("argonaut-races")
}
/// The copies of one question. Nothing for a name that is none of ours, whatever a stored chat may say.
pub(super) fn of(paths: &Paths, race: &str) -> Option<PathBuf> {
    chats::valid(race).then(|| home(paths).join(race))
}
pub(super) fn tree(dir: &Path, i: usize) -> PathBuf {
    dir.join(i.to_string())
}

/// What belongs to a folder, by its path from there. Git says it, and where there is none its rules are followed.
pub(super) fn names(root: &Path) -> Vec<PathBuf> {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let args = [
        "ls-files",
        "-z",
        "--cached",
        "--others",
        "--exclude-standard",
    ];
    let known = has_git(root).then(|| git(root, &args, None).ok()).flatten();
    let mut out: Vec<PathBuf> = match known {
        Some(all) => all
            .split(|b| *b == 0)
            .filter(|n| !n.is_empty())
            .map(|n| OsStr::from_bytes(n).into())
            .collect(),
        None => ignore::WalkBuilder::new(root)
            .hidden(false)
            .parents(false)
            .follow_links(false)
            .require_git(false)
            .filter_entry(|e| e.file_name() != ".git")
            .build()
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_some_and(|t| !t.is_dir()))
            .filter_map(|e| Some(e.path().strip_prefix(root).ok()?.to_owned()))
            .take(FILES + 1)
            .collect(),
    };
    out.retain(|n| n.components().all(|c| matches!(c, Component::Normal(_))));
    out.sort();
    out.dedup();
    out
}
pub(super) fn has_git(root: &Path) -> bool {
    root.join(".git").symlink_metadata().is_ok()
}
/// A file or a link that is there. A folder is none.
fn meta(at: &Path) -> Option<fs::Metadata> {
    at.symlink_metadata()
        .ok()
        .filter(|m| m.is_file() || m.is_symlink())
}
fn lay(from: &Path, to: &[PathBuf], names: &[PathBuf]) -> io::Result<()> {
    for name in names {
        let at = from.join(name);
        let Some(m) = meta(&at) else { continue };
        for to in to {
            let new = to.join(name);
            if let Some(dir) = new.parent() {
                fs::create_dir_all(dir)?
            }
            if m.is_symlink() {
                symlink(fs::read_link(&at)?, &new)?
            } else {
                fs::copy(&at, &new)?;
                // the same moment says later that nobody has touched it
                fs::File::open(&new)?.set_modified(m.modified()?)?
            }
        }
    }
    Ok(())
}
fn spread(from: &Path, to: &[PathBuf], names: &[PathBuf]) -> io::Result<()> {
    let hands = std::thread::available_parallelism().map_or(2, |n| n.get().min(6));
    let each = names.len().div_ceil(hands).max(1);
    std::thread::scope(|s| {
        let all: Vec<_> = names
            .chunks(each)
            .map(|some| s.spawn(move || lay(from, to, some)))
            .collect();
        all.into_iter().try_for_each(|t| {
            t.join()
                .unwrap_or_else(|_| Err(io::Error::other("it broke")))
        })
    })
}
/// `n` copies and the one beside them.
pub(super) fn make(root: &Path, dir: &Path, n: usize) -> Result<(), String> {
    let done = lay_out(root, dir, n);
    if done.is_err() {
        clear(dir)
    }
    done
}
fn lay_out(root: &Path, dir: &Path, n: usize) -> Result<(), String> {
    let names = names(root);
    let bytes: u64 = names
        .iter()
        .filter_map(|n| meta(&root.join(n)))
        .map(|m| m.len())
        .sum();
    if names.len() > FILES || bytes > BYTES {
        return Err("This project is too large to be copied for each model. In the mode that only reads they all look at the same files".into());
    }
    let broken = |_| "The project could not be copied".to_owned();
    storage::private(dir).map_err(broken)?;
    let free = argonaut_platform::room(dir).map_err(broken)?;
    if bytes * (n as u64 + 1) + SPARE > free {
        return Err("There is too little space on the disk for the copies".into());
    }
    let base = dir.join(BASE);
    storage::private(&base).map_err(broken)?;
    let trees: Vec<_> = (0..n).map(|i| tree(dir, i)).collect();
    for tree in &trees {
        // With it a model sees the history and its own changes. It goes without where there is no commit yet.
        let at = tree.to_str().ok_or("The project could not be copied")?;
        let add = ["worktree", "add", "--detach", "--no-checkout", at, "HEAD"];
        if !has_git(root)
            || git(root, &add, None).is_err()
            || git(tree, &["read-tree", "HEAD"], None).is_err()
        {
            fs::create_dir_all(tree).map_err(broken)?
        }
    }
    spread(root, std::slice::from_ref(&base), &names).map_err(broken)?;
    spread(&base, &trees, &names).map_err(broken)
}
/// One copy has done its work. With the last one goes what lies beside them.
pub(super) fn drop(dir: &Path, tree: &Path) {
    if tree.parent() == Some(dir) {
        let_go(tree);
        let left = fs::read_dir(dir).into_iter().flatten().flatten();
        if left.into_iter().all(|e| e.file_name() == BASE) {
            let _ = fs::remove_dir_all(dir);
        }
    }
}
/// All copies of a question.
pub(super) fn clear(dir: &Path) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_name() != BASE {
            let_go(&e.path())
        }
    }
    let _ = fs::remove_dir_all(dir);
}
fn let_go(tree: &Path) {
    if let (true, Some(at)) = (has_git(tree), tree.to_str()) {
        let _ = git(tree, &["worktree", "remove", "--force", at], None);
    }
    let _ = fs::remove_dir_all(tree);
}

/// One file that is not as it was.
struct Change {
    name: PathBuf,
    old: Option<Vec<u8>>,
    new: Option<Vec<u8>>,
    mode: Option<u32>,
}
fn every(dir: &Path, at: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(at).into_iter().flatten().flatten() {
        let path = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() => every(dir, &path, out),
            _ => out.extend(path.strip_prefix(dir).ok().map(Path::to_owned)),
        }
    }
}
/// What a model has changed, and what of it can not come along: links, and what is too large or may hold keys.
fn changed(base: &Path, tree: &Path) -> (Vec<Change>, Vec<PathBuf>) {
    let mut all = names(tree);
    every(base, base, &mut all);
    all.sort();
    all.dedup();
    let (mut out, mut left) = (vec![], vec![]);
    for name in all {
        let (a, b) = (base.join(&name), tree.join(&name));
        let (was, is) = (meta(&a), meta(&b));
        let mode = |m: &fs::Metadata| m.permissions().mode() & 0o777;
        match (&was, &is) {
            (None, None) => continue,
            (Some(x), Some(y)) if x.is_symlink() && y.is_symlink() => {
                if fs::read_link(&a).ok() != fs::read_link(&b).ok() {
                    left.push(name)
                }
                continue;
            }
            (Some(x), Some(y))
                if x.is_file()
                    && (x.len(), x.modified().ok(), mode(x))
                        == (y.len(), y.modified().ok(), mode(y)) =>
            {
                continue;
            }
            _ => {}
        }
        let plain = |m: &Option<fs::Metadata>| {
            m.as_ref()
                .is_none_or(|m| m.is_file() && m.len() <= edits::MAX)
        };
        if !plain(&was) || !plain(&is) || policy::sensitive(&name) {
            left.push(name);
            continue;
        }
        let read = |at: &Path, m: &Option<fs::Metadata>| match m {
            Some(_) => fs::read(at).map(Some),
            None => Ok(None),
        };
        let (Ok(old), Ok(new)) = (read(&a, &was), read(&b, &is)) else {
            left.push(name);
            continue;
        };
        let mode = is.as_ref().map(mode);
        if old != new || was.as_ref().map(|m| m.permissions().mode() & 0o777) != mode {
            out.push(Change {
                name,
                old,
                new,
                mode,
            })
        }
    }
    (out, left)
}
#[derive(Default, Debug)]
pub(super) struct Taken {
    /// what was written into the project
    pub files: Vec<String>,
    /// what was not, and is gone with the copy
    pub left: Vec<String>,
}
#[derive(Debug)]
pub(super) enum Not {
    /// these are changed in the project too, in the same places
    Conflicts(Vec<String>),
    Problem(String),
}
/// How one file gets there.
enum Way {
    /// as if the model had worked in the project: what was kept of its steps counts there from now on
    Steps(Option<Vec<u8>>, Vec<u8>, Vec<V>),
    /// with a copy of its own for the way back
    Whole(Box<Edit>),
    /// only what may be done with it
    Mode,
}
/// What can be taken back while it is not all there.
enum Done {
    File(PathBuf, Option<Vec<u8>>, Option<u32>),
    Step(V),
}
fn shown(all: impl IntoIterator<Item = PathBuf>) -> Vec<String> {
    all.into_iter().map(|n| n.display().to_string()).collect()
}
/// It lies in the project, also when folders on the way are links.
fn inside(root: &Path, at: &Path) -> bool {
    let near = at.ancestors().skip(1).find(|p| p.exists());
    near.and_then(|p| p.canonicalize().ok())
        .is_some_and(|p| root.canonicalize().is_ok_and(|r| p.starts_with(r)))
}
fn whole(at: &Path, old: Option<Vec<u8>>, new: Option<Vec<u8>>, mode: Option<u32>) -> Edit {
    Edit::turns(at, old, new, mode).part_of("race")
}
/// The changes of one model come into the project: all of them, or none. `chat` is the one that made them, and it goes
/// on there.
pub(super) fn take(
    paths: &Paths,
    root: &Path,
    dir: &Path,
    tree: &Path,
    chat: &str,
) -> Result<Taken, Not> {
    let base = dir.join(BASE);
    if !base.is_dir() || !tree.is_dir() {
        return Err(Not::Problem("The copy of this answer is gone".into()));
    }
    let (all, left) = changed(&base, tree);
    let kept = edits::changes(paths, chat);
    let (mut ready, mut conflicts) = (vec![], vec![]);
    for c in all {
        let at = root.join(&c.name);
        let ours = match edits::content(&at) {
            Ok(ours) if inside(root, &at) => ours,
            _ => {
                conflicts.push(c.name);
                continue;
            }
        };
        let way = if ours == c.new {
            if c.new.is_none() || c.old != c.new {
                continue;
            }
            Way::Mode
        } else if ours == c.old {
            match (
                steps(&kept, &tree.join(&c.name), &c.old, &c.new),
                c.new.clone(),
            ) {
                (Some(steps), Some(new)) => Way::Steps(ours, new, steps),
                (_, new) => Way::Whole(Box::new(whole(&at, ours, new, c.mode))),
            }
        } else {
            let (Some(old), Some(ours), Some(new)) = (&c.old, ours, &c.new) else {
                conflicts.push(c.name);
                continue;
            };
            match joined(old, &ours, new).map_err(Not::Problem)? {
                Some(all) if all == ours => continue,
                Some(all) => Way::Whole(Box::new(whole(&at, Some(ours), Some(all), c.mode))),
                None => {
                    conflicts.push(c.name);
                    continue;
                }
            }
        };
        ready.push((c.name, at, way, c.mode))
    }
    if !conflicts.is_empty() {
        return Err(Not::Conflicts(shown(conflicts)));
    }
    let mut done = vec![];
    let mut moved = BTreeMap::new();
    for (_, at, way, mode) in &ready {
        if let Err(e) = put(paths, chat, at, way, *mode, &mut done) {
            back(paths, chat, done);
            return Err(Not::Problem(e));
        }
        if let Way::Steps(_, _, steps) = way {
            moved.extend(steps.iter().map(|r| (s(&r["step"]).to_owned(), at.clone())))
        }
    }
    settle(paths, chat, tree, &moved);
    // folders that were emptied there go here too
    for (name, at, way, _) in &ready {
        if matches!(way, Way::Whole(_)) && !at.exists() {
            let on_the_way = name.ancestors().skip(1).filter(|p| *p != Path::new(""));
            for p in on_the_way.take_while(|p| !tree.join(p).exists()) {
                if fs::remove_dir(root.join(p)).is_err() {
                    break;
                }
            }
        }
    }
    Ok(Taken {
        files: shown(ready.into_iter().map(|r| r.0)),
        left: shown(left),
    })
}
fn put(
    paths: &Paths,
    chat: &str,
    at: &Path,
    way: &Way,
    mode: Option<u32>,
    done: &mut Vec<Done>,
) -> Result<(), String> {
    let broken = |_| format!("{} could not be written", at.display());
    let had = meta(at).map(|m| m.permissions().mode() & 0o777);
    match way {
        Way::Steps(ours, new, _) => {
            if let Some(dir) = at.parent() {
                fs::create_dir_all(dir).map_err(broken)?
            }
            edits::save(at, new, mode).map_err(broken)?;
            done.push(Done::File(at.into(), ours.clone(), had))
        }
        Way::Whole(edit) => {
            let step = token();
            edit.apply(paths, chat, &step)?;
            done.push(Done::Step(json!(step)));
        }
        Way::Mode => {}
    }
    if let Some(mode) = mode.filter(|m| at.exists() && had != Some(*m)) {
        fs::set_permissions(at, fs::Permissions::from_mode(mode)).map_err(broken)?
    }
    Ok(())
}
fn back(paths: &Paths, chat: &str, done: Vec<Done>) {
    for d in done.into_iter().rev() {
        match d {
            Done::File(at, Some(was), mode) => {
                let _ = edits::save(&at, &was, mode);
            }
            Done::File(at, None, _) => {
                let _ = fs::remove_file(at);
            }
            Done::Step(step) => {
                edits::undo(paths, chat, &[step], false);
            }
        }
    }
}
/// The steps that lead from the one state of a file to the other without a gap.
fn steps(kept: &[V], at: &Path, old: &Option<Vec<u8>>, new: &Option<Vec<u8>>) -> Option<Vec<V>> {
    let hex = |d: &Option<Vec<u8>>| compact::hex(d.as_deref().unwrap_or_default());
    let all: Vec<_> = kept
        .iter()
        .filter(|r| Path::new(s(&r["path"])) == at && r["state"] != "undone")
        .cloned()
        .collect();
    let (first, last) = (all.first()?, all.last()?);
    (first["existed"] == old.is_some()
        && first["before"] == hex(old)
        && last["after"] == hex(new)
        && all.windows(2).all(|w| w[0]["after"] == w[1]["before"]))
    .then_some(all)
}
/// What is kept of the steps in the copy is about the files of the project now, or about nothing.
fn settle(paths: &Paths, chat: &str, tree: &Path, moved: &BTreeMap<String, PathBuf>) {
    for mut r in edits::changes(paths, chat) {
        if !Path::new(s(&r["path"])).starts_with(tree) {
            continue;
        }
        let at = edits::folder(paths, chat).join(format!("{}.json", s(&r["step"])));
        if let Some(path) = moved.get(s(&r["step"])) {
            r["path"] = json!(path);
            remove(&mut r, "now");
            let _ = storage::store(&at, &r);
        } else {
            for end in ["after", "before", "json"] {
                let _ = fs::remove_file(at.with_extension(end));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(at: &Path, text: &str) {
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(at, text).unwrap()
    }
    fn read(at: PathBuf) -> String {
        fs::read_to_string(at).unwrap()
    }
    struct Place {
        _dir: tempfile::TempDir,
        paths: Paths,
        root: PathBuf,
        race: PathBuf,
    }
    /// A project with two copies.
    fn place(with_git: bool) -> Place {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path().canonicalize().unwrap();
        let root = top.join("work");
        write(&root.join("src/one.txt"), "a\nb\nc\nd\ne\nf\n");
        write(&root.join("src/two.txt"), "two\n");
        write(&root.join("old/gone.txt"), "gone\n");
        write(&root.join(".gitignore"), "/out\n");
        write(&root.join("out/large"), "built");
        symlink("src/two.txt", root.join("link")).unwrap();
        if with_git {
            for args in [
                &["init", "-q"][..],
                &["add", "."],
                &[
                    "-c",
                    "user.name=a",
                    "-c",
                    "user.email=a@b",
                    "commit",
                    "-qm",
                    "one",
                ],
            ] {
                git(&root, args, None).unwrap();
            }
        }
        // what is not in a commit yet is there too
        write(&root.join("src/two.txt"), "two, changed\n");
        write(&root.join("new.txt"), "new\n");
        let paths = Paths {
            home: top.clone(),
            config: top.join("cfg/config.json"),
            state: top.join("state/argonaut"),
        };
        storage::store(&paths.config, &json!({})).unwrap();
        let race = of(&paths, "abc").unwrap();
        make(&root, &race, 2).unwrap();
        Place {
            _dir: dir,
            paths,
            root,
            race,
        }
    }

    #[test]
    fn a_copy_is_the_project_as_it_is_now() {
        for with_git in [true, false] {
            let p = place(with_git);
            let t = tree(&p.race, 1);
            assert_eq!(read(t.join("src/two.txt")), "two, changed\n");
            assert_eq!(read(t.join("new.txt")), "new\n");
            assert_eq!(
                fs::read_link(t.join("link")).unwrap(),
                Path::new("src/two.txt")
            );
            assert!(!t.join("out").exists(), "what is ignored stays where it is");
            assert!(changed(&p.race.join(BASE), &t).0.is_empty());
            if with_git {
                let said = git(&t, &["status", "--porcelain"], None).unwrap();
                let here = git(&p.root, &["status", "--porcelain"], None).unwrap();
                assert_eq!(said, here, "and Git says the same of it");
            }
            drop(&p.race, &tree(&p.race, 0));
            assert!(p.race.exists() && t.exists());
            drop(&p.race, &t);
            assert!(!p.race.exists(), "nothing is left");
            if with_git {
                let trees = git(&p.root, &["worktree", "list", "--porcelain"], None).unwrap();
                let trees = String::from_utf8(trees).unwrap();
                assert_eq!(trees.matches("worktree ").count(), 1, "{trees}");
            }
        }
    }
    #[test]
    fn what_a_model_has_done_comes_over_and_can_be_taken_back() {
        let p = place(true);
        let t = tree(&p.race, 0);
        // two steps with the tools, the rest with commands
        for (i, (old, new)) in [("b\n", "B\n"), ("B\n", "B!\n")].into_iter().enumerate() {
            let args = json!({"old":old,"new":new});
            let edit = Edit::plan("edit_file", &args, &t.join("src/one.txt")).unwrap();
            edit.apply(&p.paths, "aa", &format!("{i}a")).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(2))
        }
        fs::remove_dir_all(t.join("old")).unwrap();
        write(&t.join("deep/er/run.sh"), "echo\n");
        fs::set_permissions(t.join("deep/er/run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
        write(&t.join("out/more"), "ignored");
        write(&t.join(".env"), "KEY=1");
        // somebody works in the project meanwhile, elsewhere in the same file
        let took = take(&p.paths, &p.root, &p.race, &t, "aa").unwrap();
        assert_eq!(
            took.files,
            ["deep/er/run.sh", "old/gone.txt", "src/one.txt"]
        );
        assert_eq!(took.left, [".env"]);
        assert_eq!(read(p.root.join("src/one.txt")), "a\nB!\nc\nd\ne\nf\n");
        assert!(!p.root.join("old").exists() && !p.root.join(".env").exists());
        let mode = fs::metadata(p.root.join("deep/er/run.sh")).unwrap();
        assert_eq!(mode.permissions().mode() & 0o777, 0o755);
        assert_eq!(read(p.root.join("src/two.txt")), "two, changed\n");

        // both steps are as good as any that were made here, and the rest has a way back too
        let rows = edits::changes(&p.paths, "aa");
        assert_eq!(rows.len(), 4);
        let all: Vec<V> = rows.iter().map(|r| r["step"].clone()).collect();
        let back = edits::undo(&p.paths, "aa", &all, false);
        assert!(back.iter().all(|r| r["result"] == "undone"), "{back:?}");
        assert_eq!(read(p.root.join("src/one.txt")), "a\nb\nc\nd\ne\nf\n");
        assert_eq!(read(p.root.join("old/gone.txt")), "gone\n");
        assert!(!p.root.join("deep/er/run.sh").exists());
    }
    #[test]
    fn what_was_changed_here_meanwhile_is_not_lost() {
        let p = place(true);
        let t = tree(&p.race, 0);
        write(&t.join("src/one.txt"), "a\nb\nc\nd\ne\nF\n");
        write(&t.join("src/two.txt"), "theirs\n");
        write(&p.root.join("src/one.txt"), "A\nb\nc\nd\ne\nf\n");
        write(&p.root.join("src/two.txt"), "ours\n");
        let Err(Not::Conflicts(names)) = take(&p.paths, &p.root, &p.race, &t, "aa") else {
            panic!("the same line can not be both")
        };
        assert_eq!(names, ["src/two.txt"]);
        assert_eq!(read(p.root.join("src/one.txt")), "A\nb\nc\nd\ne\nf\n");
        write(&p.root.join("src/two.txt"), "two, changed\n");
        let took = take(&p.paths, &p.root, &p.race, &t, "aa").unwrap();
        assert_eq!(took.files, ["src/one.txt", "src/two.txt"]);
        assert_eq!(read(p.root.join("src/one.txt")), "A\nb\nc\nd\ne\nF\n");
        assert_eq!(read(p.root.join("src/two.txt")), "theirs\n");
    }
    #[test]
    fn a_link_does_not_lead_out_of_the_project() {
        let p = place(false);
        let t = tree(&p.race, 0);
        write(&t.join("src/three.txt"), "three\n");
        let away = p.paths.home.join("away");
        fs::rename(p.root.join("src"), &away).unwrap();
        symlink(&away, p.root.join("src")).unwrap();
        let said = take(&p.paths, &p.root, &p.race, &t, "aa");
        assert!(matches!(said, Err(Not::Conflicts(_))), "{said:?}");
        assert!(!away.join("three.txt").exists());
    }
}
